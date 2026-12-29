#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::sync::Arc;
use std::time::SystemTime;

use archive_core::{
    ArchiveEntry, ArchiveError, ArchiveFormat, OperationReport, TarCompression, add_to_archive,
    create_7z, create_tar, create_zip, extract_all, extract_entry_with_password,
    extract_selection, list_entries_with_password, remove_entries_from_archive,
    rename_entry_in_archive, replace_entry_in_archive, test_archive_with_password,
};
use eframe::egui;
#[cfg(windows)]
mod explorer_settings;
use rust_core_filesystem::size_format::format_bytes_compact;
use rust_core_filesystem::temp::create_temp_dir;
use rust_core_platform::os_functions::open_file;

/// Office-Akzentfarbe.
const ACCENT: egui::Color32 = egui::Color32::from_rgb(0x0F, 0x6C, 0xBD);

// Codepoints aus "Segoe Fluent Icons" bzw. "Segoe MDL2 Assets".
const ICON_FOLDER: u32 = 0xE8B7;
const ICON_FILE: u32 = 0xE7C3;
const ICON_OPEN: u32 = 0xE8E5;
const ICON_CREATE: u32 = 0xE710;
const ICON_ADD: u32 = 0xE8F4;
const ICON_EXTRACT: u32 = 0xE896;
const ICON_DELETE: u32 = 0xE74D;
const ICON_RENAME: u32 = 0xE8AC;
const ICON_EDIT: u32 = 0xE70F;
const ICON_TEST: u32 = 0xE73E;
const ICON_PROPERTIES: u32 = 0xE946;
const ICON_THEME: u32 = 0xE706;
const ICON_MOON: u32 = 0xE708;
const ICON_SEARCH: u32 = 0xE721;

const APP_ICON: &[u8] = include_bytes!("../../../assets/icons/archivetool.png");

#[cfg(windows)]
const EXPLORER_CONFIG: rust_core_explorer::AssociationConfig<'static> =
    rust_core_explorer::AssociationConfig {
        app_name: "ArchiveTool",
        prog_id: "ArchiveTool.Archive",
        description: "ArchiveTool-Archiv",
        extensions: &[
            "zip", "7z", "iso", "tar", "tgz", "tbz2", "tbz", "txz", "tzst", "tlz4", "cpio", "cab",
        ],
        default_exclusions: &[],
    };

#[cfg(windows)]
const ICON_FAMILY: &str = "segoe_icons";

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1120.0, 720.0])
        .with_min_inner_size([760.0, 520.0])
        .with_title("ArchiveTool");
    if let Ok(icon) = eframe::icon_data::from_png_bytes(APP_ICON) {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Archive",
        options,
        Box::new(|cc| {
            let mut app = ArchiveApp {
                icons: Icons::install(&cc.egui_ctx),
                ..Default::default()
            };
            if let Some(path) = std::env::args_os().nth(1) {
                app.open_archive_path(PathBuf::from(path));
            }
            Ok(Box::new(app))
        }),
    )
}

/// Symbolschrift für Ribbon-Icons. Fällt auf Unicode-Zeichen zurück, wenn die
/// Windows-Icon-Schrift nicht vorhanden ist.
#[derive(Default)]
struct Icons {
    family: Option<egui::FontFamily>,
    logo: Option<egui::TextureHandle>,
}

impl Icons {
    fn install(ctx: &egui::Context) -> Self {
        let logo = eframe::icon_data::from_png_bytes(APP_ICON)
            .ok()
            .map(|icon| {
                let image = egui::ColorImage::from_rgba_unmultiplied(
                    [icon.width as usize, icon.height as usize],
                    &icon.rgba,
                );
                ctx.load_texture("archivetool_logo", image, egui::TextureOptions::LINEAR)
            });
        #[cfg(target_os = "windows")]
        {
            let fonts_dir = std::env::var_os("WINDIR")
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
                .join("Fonts");

            for file in ["SegoeIcons.ttf", "segmdl2.ttf"] {
                let Ok(bytes) = std::fs::read(fonts_dir.join(file)) else {
                    continue;
                };

                let mut definitions = egui::FontDefinitions::default();
                definitions.font_data.insert(
                    ICON_FAMILY.to_owned(),
                    Arc::new(egui::FontData::from_owned(bytes)),
                );
                definitions.families.insert(
                    egui::FontFamily::Name(ICON_FAMILY.into()),
                    vec![ICON_FAMILY.to_owned()],
                );
                ctx.set_fonts(definitions);
                return Self {
                    family: Some(egui::FontFamily::Name(ICON_FAMILY.into())),
                    logo,
                };
            }
        }

        let _ = ctx;
        Self { family: None, logo }
    }

    fn glyph(&self, codepoint: u32, fallback: &'static str) -> String {
        if self.family.is_some() {
            char::from_u32(codepoint).unwrap_or(' ').to_string()
        } else {
            fallback.to_owned()
        }
    }

    fn family(&self) -> egui::FontFamily {
        self.family
            .clone()
            .unwrap_or(egui::FontFamily::Proportional)
    }

    fn font(&self, size: f32) -> egui::FontId {
        egui::FontId::new(size, self.family())
    }
}

#[derive(Debug, Clone, Copy)]
enum ClickKind {
    Single,
    Toggle,
    Range,
}

/// Sortierbare Spalten der Dateiliste.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SortColumn {
    #[default]
    Name,
    Size,
    Compressed,
    Kind,
}

/// Aktionen aus dem Kontextmenü der Dateiliste.
#[derive(Debug, Clone, Copy)]
enum RowAction {
    OpenNested,
    Extract,
    Edit,
    Rename,
    Delete,
    Properties,
}

/// Meldung mit mehreren Details, z. B. Fehler pro Eintrag.
#[derive(Clone, Default)]
struct ReportWindow {
    title: String,
    summary: String,
    details: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum CreateFormat {
    #[default]
    Zip,
    SevenZip,
    Tar(TarCompression),
}

impl CreateFormat {
    const ALL: [Self; 8] = [
        Self::Zip,
        Self::SevenZip,
        Self::Tar(TarCompression::None),
        Self::Tar(TarCompression::Gzip),
        Self::Tar(TarCompression::Bzip2),
        Self::Tar(TarCompression::Xz),
        Self::Tar(TarCompression::Zstd),
        Self::Tar(TarCompression::Lz4),
    ];

    fn extension(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::SevenZip => "7z",
            Self::Tar(TarCompression::None) => "tar",
            Self::Tar(TarCompression::Gzip) => "tar.gz",
            Self::Tar(TarCompression::Bzip2) => "tar.bz2",
            Self::Tar(TarCompression::Xz) => "tar.xz",
            Self::Tar(TarCompression::Zstd) => "tar.zst",
            Self::Tar(TarCompression::Lz4) => "tar.lz4",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Zip => "ZIP",
            Self::SevenZip => "7Z",
            Self::Tar(TarCompression::None) => "TAR",
            Self::Tar(TarCompression::Gzip) => "TAR.GZ",
            Self::Tar(TarCompression::Bzip2) => "TAR.BZ2",
            Self::Tar(TarCompression::Xz) => "TAR.XZ",
            Self::Tar(TarCompression::Zstd) => "TAR.ZST",
            Self::Tar(TarCompression::Lz4) => "TAR.LZ4",
        }
    }
}

#[derive(Default)]
struct CreateArchiveWindow {
    format: CreateFormat,
    inputs: Vec<PathBuf>,
    output: String,
    password: String,
    error: Option<String>,
}

/// Abfrage des Passworts für ein verschlüsseltes Archiv.
#[derive(Default)]
struct PasswordPrompt {
    path: PathBuf,
    password: String,
    error: Option<String>,
    clear_nested: bool,
}

struct EditSession {
    archive_path: PathBuf,
    entry_name: String,
    temp_dir: PathBuf,
    file_path: PathBuf,
    original_size: u64,
    original_modified: Option<SystemTime>,
    error: Option<String>,
}

#[derive(Default)]
struct EntryView {
    search: String,
    column: SortColumn,
    ascending: bool,
    indices: Vec<usize>,
}

struct NestedArchive {
    parent: PathBuf,
    _temp: tempfile::TempDir,
}

struct ArchiveApp {
    archive_path: Option<PathBuf>,
    nested_archives: Vec<NestedArchive>,
    entries: Vec<ArchiveEntry>,
    entry_view: Option<EntryView>,
    entries_size: u64,
    selection: BTreeSet<usize>,
    anchor: Option<usize>,
    status: String,
    search: String,
    dark_mode: bool,
    icons: Icons,
    confirm_delete: bool,
    show_properties: bool,
    report: Option<ReportWindow>,
    sort_column: SortColumn,
    sort_ascending: bool,
    rename_from: Option<String>,
    rename_to: String,
    rename_error: Option<String>,
    rename_focus: bool,
    edit_session: Option<EditSession>,
    confirm_close_edit: bool,
    allow_close: bool,
    create_archive_window: Option<CreateArchiveWindow>,
    /// Bekannte Passwörter je Archivpfad, damit erneute Abfragen entfallen.
    passwords: HashMap<PathBuf, String>,
    password_prompt: Option<PasswordPrompt>,
    #[cfg(windows)]
    show_explorer_window: bool,
    #[cfg(windows)]
    explorer_settings: Option<explorer_settings::ExplorerSettings>,
}

impl Default for ArchiveApp {
    fn default() -> Self {
        Self {
            archive_path: None,
            nested_archives: Vec::new(),
            entries: Vec::new(),
            entry_view: None,
            entries_size: 0,
            selection: BTreeSet::new(),
            anchor: None,
            status: String::new(),
            search: String::new(),
            dark_mode: false,
            icons: Icons::default(),
            confirm_delete: false,
            show_properties: false,
            report: None,
            sort_column: SortColumn::Name,
            sort_ascending: true,
            rename_from: None,
            rename_to: String::new(),
            rename_error: None,
            rename_focus: false,
            edit_session: None,
            confirm_close_edit: false,
            allow_close: false,
            create_archive_window: None,
            passwords: HashMap::new(),
            password_prompt: None,
            #[cfg(windows)]
            show_explorer_window: false,
            #[cfg(windows)]
            explorer_settings: None,
        }
    }
}

impl ArchiveApp {
    #[cfg(windows)]
    fn explorer_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_explorer_window;
        if !open {
            return;
        }
        egui::Window::new("Windows-Explorer")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                if let Some(settings) = self.explorer_settings.as_ref() {
                    let mut open_with = settings.open_with;
                    let mut default_app = settings.default_app;
                    let open_changed = ui.checkbox(&mut open_with, "In „Öffnen mit“ anzeigen").changed();
                    let default_changed = ui.checkbox(&mut default_app, "Als Standard-App registrieren").changed();
                    if open_changed || default_changed {
                        if open_changed && !open_with {
                            default_app = false;
                        } else if default_app {
                            open_with = true;
                        }
                        self.update_explorer_integration(open_with, default_app);
                    }
                    ui.label(egui::RichText::new("Windows kann die Bestätigung der Standard-App in den Einstellungen verlangen.").small().weak());
                }
                ui.add_space(8.0);
                ui.label(&self.status);
            });
        self.show_explorer_window = open;
    }

    #[cfg(windows)]
    fn open_explorer_window(&mut self) {
        self.show_explorer_window = true;
        match explorer_settings::ExplorerSettings::load() {
            Ok(settings) => {
                self.explorer_settings = Some(settings);
                self.status.clear();
            }
            Err(error) => {
                self.explorer_settings = None;
                self.status = error;
            }
        }
    }

    #[cfg(windows)]
    fn update_explorer_integration(&mut self, open_with: bool, default_app: bool) {
        let Some(settings) = self.explorer_settings.as_mut() else {
            return;
        };
        // Vor Änderungen prüfen, ob die bisherigen Zuordnungen gespeichert werden können.
        if let Err(error) = settings.save() {
            self.status =
                format!("Explorer-Einstellungen konnten nicht gespeichert werden: {error}");
            return;
        }
        let result = rust_core_explorer::sync(
            &EXPLORER_CONFIG,
            open_with,
            default_app,
            &mut settings.backup,
        );
        if result.is_ok() {
            settings.open_with = open_with;
            settings.default_app = default_app;
        }
        // Auch bei einem Fehler kann sync bereits Sicherungen ergänzt haben.
        let saved = settings.save();
        self.status = match (result, saved) {
            (Ok(()), Ok(())) => "Explorer-Einstellungen übernommen.".into(),
            (Err(error), Ok(())) => format!("Explorer-Integration fehlgeschlagen: {error}"),
            (_, Err(error)) => {
                format!("Explorer-Einstellungen konnten nicht gespeichert werden: {error}")
            }
        };
    }

    fn archive_password(&self, path: &Path) -> Option<&str> {
        self.passwords.get(path).map(String::as_str)
    }

    fn open_archive_path(&mut self, path: PathBuf) {
        if self.load_archive(path, true) {
            self.nested_archives.clear();
        }
    }

    fn load_archive(&mut self, path: PathBuf, clear_nested: bool) -> bool {
        if self
            .edit_session
            .as_ref()
            .is_some_and(|session| session.archive_path != path)
        {
            self.status = "Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into();
            return false;
        }
        let password = self.archive_password(&path).map(str::to_string);
        match list_entries_with_password(&path, password.as_deref()) {
            Ok(entries) => {
                self.finish_archive_open(path, entries);
                true
            }
            Err(ArchiveError::PasswordRequired(_)) | Err(ArchiveError::WrongPassword(_))
                if clear_nested =>
            {
                self.password_prompt = Some(PasswordPrompt {
                    path,
                    clear_nested: true,
                    ..Default::default()
                });
                false
            }
            Err(error) => {
                self.status = format!("Archiv konnte nicht geöffnet werden: {error}");
                false
            }
        }
    }

    fn finish_archive_open(&mut self, path: PathBuf, entries: Vec<ArchiveEntry>) {
        self.archive_path = Some(path.clone());
        self.set_entries(entries);
        self.selection.clear();
        self.anchor = None;
        self.search.clear();
        self.status = format!(
            "{} Einträge aus {} geladen",
            self.entries.len(),
            path.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Archiv")
        );
    }

    /// Übernimmt ein eingegebenes Passwort und öffnet das Archiv bei Erfolg.
    fn complete_password_prompt(&mut self) {
        let Some(prompt) = self.password_prompt.take() else {
            return;
        };
        if prompt.password.is_empty() {
            self.password_prompt = Some(PasswordPrompt {
                error: Some("Bitte ein Passwort eingeben.".into()),
                ..prompt
            });
            return;
        }
        match list_entries_with_password(&prompt.path, Some(&prompt.password)) {
            Ok(entries) => {
                self.passwords
                    .insert(prompt.path.clone(), prompt.password);
                if prompt.clear_nested {
                    self.nested_archives.clear();
                }
                self.finish_archive_open(prompt.path, entries);
            }
            Err(error) => {
                self.password_prompt = Some(PasswordPrompt {
                    error: Some(error.to_string()),
                    password: String::new(),
                    ..prompt
                });
            }
        }
    }

    fn password_prompt_window(&mut self, ctx: &egui::Context) {
        if self.password_prompt.is_none() {
            return;
        }
        let mut submit = false;
        let mut cancel = false;
        let screen = ctx.content_rect();
        egui::Window::new("Passwort erforderlich")
            .id(egui::Id::new("password_prompt"))
            .collapsible(false)
            .resizable(false)
            .default_width((screen.width() - 32.0).clamp(220.0, 380.0))
            .constrain_to(screen)
            .show(ctx, |ui| {
                let prompt = self.password_prompt.as_mut().unwrap();
                let name = prompt
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| prompt.path.display().to_string());
                ui.label(format!("{name} ist verschlüsselt."));
                let response = ui.add(
                    egui::TextEdit::singleline(&mut prompt.password)
                        .password(true)
                        .hint_text("Passwort")
                        .desired_width(ui.available_width()),
                );
                response.request_focus();
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    submit = true;
                }
                if let Some(error) = &prompt.error {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(error)
                                .color(egui::Color32::from_rgb(0xC4, 0x2B, 0x1C)),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if filled_button(ui, "Öffnen", ACCENT).clicked() {
                        submit = true;
                    }
                    if ui.button("Abbrechen").clicked() {
                        cancel = true;
                    }
                });
            });
        if submit {
            self.complete_password_prompt();
        }
        if cancel {
            self.password_prompt = None;
        }
    }

    fn open_nested_archive(&mut self, index: usize) {
        if self.edit_session.is_some() {
            self.status = "Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into();
            return;
        }
        let Some(parent) = self.archive_path.clone() else {
            return;
        };
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        if entry.is_directory || !is_archive_name(&entry.name) {
            return;
        }
        let name = entry.name.clone();
        let temp = match tempfile::Builder::new()
            .prefix("archivetool-nested-")
            .tempdir()
        {
            Ok(temp) => temp,
            Err(error) => {
                self.status = format!("Temporärer Ordner konnte nicht erstellt werden: {error}");
                return;
            }
        };
        if let Err(error) = extract_entry_with_password(
            &parent,
            &name,
            temp.path(),
            self.archive_password(&parent),
        ) {
            self.status = format!("Archiv konnte nicht entpackt werden: {error}");
            return;
        }
        let path = temp.path().join(name.replace('\\', "/"));
        if self.load_archive(path, false) {
            self.nested_archives.push(NestedArchive {
                parent,
                _temp: temp,
            });
            self.status = "Verschachteltes Archiv geöffnet · Nur Lesezugriff".into();
        }
    }

    fn leave_nested_archive(&mut self) {
        let Some(parent) = self
            .nested_archives
            .last()
            .map(|frame| frame.parent.clone())
        else {
            return;
        };
        if self.load_archive(parent, false) {
            self.nested_archives.pop();
            self.update_entry_view();
        }
    }

    fn nested_read_only(&mut self) -> bool {
        if self.nested_archives.is_empty() {
            false
        } else {
            self.status = "Verschachtelte Archive werden schreibgeschützt geöffnet.".into();
            true
        }
    }

    fn open_archive(&mut self) {
        if let Some(path) = rfd::FileDialog::new()
            .add_filter(
                "Archive",
                &[
                    "zip", "7z", "iso", "tar", "gz", "tgz", "bz2", "tbz2", "xz", "txz", "zst",
                    "tzst", "lz4", "tlz4", "cpio", "cab",
                ],
            )
            .pick_file()
        {
            self.open_archive_path(path);
        }
    }

    fn handle_dropped_files(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() {
            return;
        }

        // Archive werden geöffnet; normale Dateien und Ordner werden in das
        // aktuell geöffnete ZIP übernommen. Die Erkennung erfolgt über Inhalt
        // und Endung, damit auch TAR-, CPIO- und CAB-Archive funktionieren.
        let archives: Vec<_> = files
            .iter()
            .filter(|path| ArchiveFormat::detect(path).is_ok())
            .cloned()
            .collect();
        if !archives.is_empty() {
            if files.len() != 1 {
                self.status = "Bitte Archive einzeln ablegen.".into();
            } else if archives.len() == 1 {
                self.open_archive_path(archives[0].clone());
            }
            return;
        }

        if self.can_update_archive() {
            self.apply_add(files);
        }
    }

    fn open_create_archive_window(&mut self) {
        if self.edit_session.is_some() {
            self.status = "Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into();
            return;
        }
        self.create_archive_window = Some(CreateArchiveWindow {
            output: "archiv.zip".into(),
            ..Default::default()
        });
    }

    fn add_create_inputs(&mut self, paths: Vec<PathBuf>) {
        let Some(window) = self.create_archive_window.as_mut() else {
            return;
        };
        for path in paths {
            if !window.inputs.contains(&path) {
                window.inputs.push(path);
            }
        }
        window.error = None;
    }

    fn create_archive_window(&mut self, ctx: &egui::Context) {
        if self.create_archive_window.is_none() {
            return;
        }

        let mut close = false;
        let mut add_files = false;
        let mut add_folder = false;
        let mut choose_output = false;
        let mut remove_index = None;
        let mut create = false;

        let screen = ctx.content_rect();
        let max_width = (screen.width() - 32.0).clamp(200.0, 480.0);
        egui::Window::new("Neues Archiv erstellen")
            .id(egui::Id::new("create_archive_window"))
            .collapsible(false)
            .resizable(true)
            .default_width(max_width)
            .max_width(max_width)
            .max_height((screen.height() - 32.0).max(160.0))
            .constrain_to(screen)
            .scroll([false, true])
            .show(ctx, |ui| {
                let window = self.create_archive_window.as_mut().unwrap();
                ui.label(egui::RichText::new("Archivformat").strong());
                let previous = window.format;
                egui::ComboBox::from_id_salt("create_format")
                    .selected_text(window.format.label())
                    .show_ui(ui, |ui| {
                        for format in CreateFormat::ALL {
                            ui.selectable_value(&mut window.format, format, format.label());
                        }
                    });
                if previous != window.format {
                    update_create_extension(window);
                }

                ui.add_space(10.0);
                ui.label(egui::RichText::new("Quelldateien und Ordner").strong());
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Dateien hinzufügen …").clicked() {
                        add_files = true;
                    }
                    if ui.button("Ordner hinzufügen …").clicked() {
                        add_folder = true;
                    }
                });

                egui::Frame::group(ui.style()).show(ui, |ui| {
                    if window.inputs.is_empty() {
                        ui.label(
                            egui::RichText::new("Noch keine Dateien oder Ordner ausgewählt.")
                                .weak(),
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(180.0)
                            .show(ui, |ui| {
                                for (index, path) in window.inputs.iter().enumerate() {
                                    ui.horizontal(|ui| {
                                        let name = path
                                            .file_name()
                                            .map(|name| name.to_string_lossy().into_owned())
                                            .unwrap_or_else(|| path.display().to_string());
                                        let kind = if path.is_dir() { "Ordner" } else { "Datei" };
                                        let label_width = (ui.available_width() - 80.0).max(20.0);
                                        ui.add_sized(
                                            [label_width, ui.spacing().interact_size.y],
                                            egui::Label::new(format!("{kind} · {name}")).truncate(),
                                        )
                                        .on_hover_text(path.display().to_string());
                                        if ui.small_button("Entfernen").clicked() {
                                            remove_index = Some(index);
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(path.display().to_string())
                                                .weak()
                                                .small(),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(path.display().to_string());
                                }
                            });
                    }
                });

                ui.add_space(10.0);
                ui.label(egui::RichText::new("Zielarchiv").strong());
                ui.horizontal(|ui| {
                    if ui.button("Durchsuchen …").clicked() {
                        choose_output = true;
                    }
                    ui.add(
                        egui::TextEdit::singleline(&mut window.output)
                            .desired_width(ui.available_width()),
                    );
                });

                ui.add_space(10.0);
                ui.label(egui::RichText::new("Passwort (optional)").strong());
                ui.add(
                    egui::TextEdit::singleline(&mut window.password)
                        .password(true)
                        .hint_text("Leer lassen für unverschlüsseltes Archiv")
                        .desired_width(ui.available_width()),
                );
                if matches!(window.format, CreateFormat::Tar(_)) && !window.password.is_empty() {
                    ui.add_space(4.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(
                                "TAR-Archive unterstützen keine Verschlüsselung. Bitte ZIP oder 7Z wählen.",
                            )
                            .weak()
                            .small(),
                        )
                        .wrap(),
                    );
                }

                if let Some(error) = &window.error {
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(error)
                                .color(egui::Color32::from_rgb(0xC4, 0x2B, 0x1C)),
                        )
                        .wrap(),
                    );
                }

                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    if filled_button(ui, "Archiv erstellen", ACCENT).clicked() {
                        create = true;
                    }
                    if ui.button("Abbrechen").clicked() {
                        close = true;
                    }
                });
            });

        if add_files {
            if let Some(paths) = rfd::FileDialog::new().pick_files() {
                self.add_create_inputs(paths);
            }
        }
        if add_folder {
            if let Some(path) = rfd::FileDialog::new().pick_folder() {
                self.add_create_inputs(vec![path]);
            }
        }
        if choose_output {
            let format = self.create_archive_window.as_ref().unwrap().format;
            if let Some(path) = rfd::FileDialog::new()
                .add_filter(
                    format!("{}-Archiv", format.label()),
                    &[format.extension().rsplit('.').next().unwrap()],
                )
                .set_file_name(format!("archiv.{}", format.extension()))
                .save_file()
            {
                if let Some(window) = self.create_archive_window.as_mut() {
                    window.output = path.display().to_string();
                }
            }
        }
        if let Some(index) = remove_index {
            if let Some(window) = self.create_archive_window.as_mut() {
                if index < window.inputs.len() {
                    window.inputs.remove(index);
                }
            }
        }
        if create {
            self.perform_create_archive();
        }
        if close {
            self.create_archive_window = None;
        }
    }

    fn perform_create_archive(&mut self) {
        let Some(window) = self.create_archive_window.as_ref() else {
            return;
        };
        let inputs = window.inputs.clone();
        let format = window.format;
        let mut output = PathBuf::from(window.output.trim());
        let password = window.password.clone();
        let password = (!password.is_empty()).then_some(password);

        let error = if inputs.is_empty() {
            Some("Bitte mindestens eine Datei oder einen Ordner hinzufügen.".to_string())
        } else if window.output.trim().is_empty() {
            Some("Bitte einen Zielpfad für das Archiv angeben.".to_string())
        } else if password.is_some() && matches!(format, CreateFormat::Tar(_)) {
            Some("TAR-Archive unterstützen keine Passwortverschlüsselung.".to_string())
        } else {
            None
        };
        if let Some(error) = error {
            self.create_archive_window.as_mut().unwrap().error = Some(error);
            return;
        }

        let Some(updated) = create_output_path(&output, format) else {
            self.create_archive_window.as_mut().unwrap().error = Some(format!(
                "Der Dateiname muss auf .{} enden.",
                format.extension()
            ));
            return;
        };
        output = updated;
        let creation = match format {
            CreateFormat::Zip => create_zip(&output, &inputs, password.as_deref()),
            CreateFormat::SevenZip => create_7z(&output, &inputs, password.as_deref()),
            CreateFormat::Tar(compression) => create_tar(&output, &inputs, compression),
        };

        match creation {
            Ok(()) => match list_entries_with_password(&output, password.as_deref()) {
                Ok(entries) => {
                    self.nested_archives.clear();
                    self.archive_path = Some(output.clone());
                    if let Some(password) = password {
                        self.passwords.insert(output.clone(), password);
                    }
                    self.set_entries(entries);
                    self.selection.clear();
                    self.anchor = None;
                    self.search.clear();
                    self.status = format!("Archiv erstellt: {}", output.display());
                    self.create_archive_window = None;
                }
                Err(error) => {
                    self.status =
                        format!("Archiv erstellt, konnte aber nicht geöffnet werden: {error}");
                    self.create_archive_window = None;
                }
            },
            Err(error) => {
                self.create_archive_window.as_mut().unwrap().error =
                    Some(format!("Archiv konnte nicht erstellt werden: {error}"));
            }
        }
    }

    /// Lädt die Einträge des aktuellen Archivs neu, ohne die Auswahl zu verlieren.
    fn reload(&mut self) {
        let Some(path) = self.archive_path.clone() else {
            return;
        };
        let password = self.archive_password(&path).map(str::to_string);
        match list_entries_with_password(&path, password.as_deref()) {
            Ok(entries) => {
                self.set_entries(entries);
                self.selection.retain(|index| *index < self.entries.len());
                if self.entries.is_empty() {
                    self.selection.clear();
                    self.anchor = None;
                }
            }
            Err(error) => {
                self.status = format!("Archiv konnte nicht neu geladen werden: {error}");
            }
        }
    }

    fn selected_names(&self) -> Vec<String> {
        self.selection
            .iter()
            .filter_map(|index| self.entries.get(*index))
            .map(|entry| entry.name.clone())
            .collect()
    }

    fn primary_selection(&self) -> Option<usize> {
        self.anchor
            .filter(|index| self.selection.contains(index))
            .or_else(|| self.selection.iter().next().copied())
    }

    fn apply_click(&mut self, index: usize, kind: ClickKind) {
        match kind {
            ClickKind::Single => {
                self.selection.clear();
                self.selection.insert(index);
                self.anchor = Some(index);
            }
            ClickKind::Toggle => {
                if !self.selection.remove(&index) {
                    self.selection.insert(index);
                }
                self.anchor = Some(index);
            }
            ClickKind::Range => {
                // Bereiche beziehen sich auf die sichtbare Reihenfolge, damit
                // die Auswahl auch nach dem Sortieren oder Filtern stimmt.
                self.update_entry_view();
                let visible = &self.entry_view.as_ref().unwrap().indices;
                let anchor = self.anchor.unwrap_or(index);
                let Some(index_pos) = visible.iter().position(|item| *item == index) else {
                    return;
                };
                let anchor_pos = visible
                    .iter()
                    .position(|item| *item == anchor)
                    .unwrap_or(index_pos);
                let (start, end) = if anchor_pos <= index_pos {
                    (anchor_pos, index_pos)
                } else {
                    (index_pos, anchor_pos)
                };
                self.selection.clear();
                for item in &visible[start..=end] {
                    self.selection.insert(*item);
                }
            }
        }
    }

    fn extract_selected(&mut self) {
        let Some(archive) = self.archive_path.clone() else {
            self.status = "Bitte zuerst ein Archiv öffnen.".into();
            return;
        };
        let names = self.selected_names();
        let Some(destination) = rfd::FileDialog::new().pick_folder() else {
            return;
        };

        let password = self.archive_password(&archive).map(str::to_string);
        let result = if names.is_empty() {
            extract_all(&archive, &destination, password.as_deref())
        } else {
            extract_selection(&archive, &names, &destination, password.as_deref())
        };

        match result {
            Ok(report) => self.finish_operation(report, "Extrahiert"),
            Err(error) => self.status = format!("Extraktion fehlgeschlagen: {error}"),
        }
    }

    fn add_files(&mut self) {
        if !self.can_update_archive() {
            return;
        }
        let Some(inputs) = rfd::FileDialog::new().pick_files() else {
            return;
        };
        self.apply_add(inputs);
    }

    fn add_folder(&mut self) {
        if !self.can_update_archive() {
            return;
        }
        let Some(directory) = rfd::FileDialog::new().pick_folder() else {
            return;
        };
        self.apply_add(vec![directory]);
    }

    fn can_update_archive(&mut self) -> bool {
        if self.nested_read_only() {
            return false;
        }
        if self.edit_session.is_some() {
            self.status = "Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into();
            return false;
        }
        let Some(archive) = self.archive_path.clone() else {
            self.status = "Bitte zuerst ein Archiv öffnen.".into();
            return false;
        };
        match ArchiveFormat::detect(&archive) {
            Ok(format) if format.supports_updates() => true,
            Ok(format) => {
                self.status = format!("Hinzufügen für {format} wird noch nicht unterstützt.");
                false
            }
            Err(error) => {
                self.status = format!("Archivformat konnte nicht erkannt werden: {error}");
                false
            }
        }
    }

    fn apply_add(&mut self, inputs: Vec<PathBuf>) {
        let Some(archive) = self.archive_path.clone() else {
            return;
        };
        if inputs.is_empty() {
            return;
        }

        match add_to_archive(&archive, &inputs) {
            Ok(report) => {
                self.reload();
                self.selection.clear();
                self.anchor = None;
                self.status = format!(
                    "Hinzugefügt: {} · ersetzt: {}",
                    report.added, report.replaced
                );
            }
            Err(error) => self.status = format!("Hinzufügen fehlgeschlagen: {error}"),
        }
    }

    fn request_delete(&mut self) {
        if self.nested_read_only() {
            return;
        }
        if self.selection.is_empty() {
            self.status = "Bitte zuerst Einträge auswählen.".into();
            return;
        }
        self.confirm_delete = true;
    }

    fn perform_delete(&mut self) {
        if self.nested_read_only() {
            return;
        }
        if self.edit_session.is_some() {
            self.status = "Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into();
            return;
        }
        let Some(archive) = self.archive_path.clone() else {
            return;
        };
        let names = self.selected_names();
        if names.is_empty() {
            return;
        }

        match remove_entries_from_archive(&archive, &names) {
            Ok(report) => {
                self.reload();
                self.selection.clear();
                self.anchor = None;
                self.status = format!("Entfernt: {} Einträge", report.removed);
            }
            Err(error) => self.status = format!("Löschen fehlgeschlagen: {error}"),
        }
    }

    fn run_test(&mut self) {
        let Some(archive) = self.archive_path.clone() else {
            self.status = "Bitte zuerst ein Archiv öffnen.".into();
            return;
        };
        let password = self.archive_password(&archive).map(str::to_string);
        match test_archive_with_password(&archive, password.as_deref()) {
            Ok(report) => self.finish_operation(report, "Geprüft"),
            Err(error) => self.status = format!("Archivprüfung fehlgeschlagen: {error}"),
        }
    }

    fn finish_operation(&mut self, report: OperationReport, verb: &str) {
        if report.is_success() {
            self.status = format!("{verb}: {} Einträge", report.processed);
            return;
        }

        self.status = format!(
            "{verb}: {} von {} Einträgen fehlgeschlagen",
            report.failures.len(),
            report.processed + report.failures.len()
        );
        self.report = Some(ReportWindow {
            title: format!("{verb} – Fehler"),
            summary: self.status.clone(),
            details: report
                .failures
                .iter()
                .map(|failure| format!("{}: {}", failure.name, failure.message))
                .collect(),
        });
    }

    fn set_entries(&mut self, entries: Vec<ArchiveEntry>) {
        self.entries_size = entries.iter().map(|entry| entry.size).sum();
        self.entries = entries;
        self.entry_view = None;
    }

    fn update_entry_view(&mut self) {
        if self.entry_view.as_ref().is_some_and(|view| {
            view.search == self.search
                && view.column == self.sort_column
                && view.ascending == self.sort_ascending
        }) {
            return;
        }

        let query = self.search.trim().to_lowercase();
        let mut indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| query.is_empty() || entry.name.to_lowercase().contains(&query))
            .map(|(index, _)| index)
            .collect();

        macro_rules! sort_indices {
            ($key:expr) => {
                if self.sort_ascending {
                    indices.sort_by_cached_key($key);
                } else {
                    indices.sort_by_cached_key(|index| std::cmp::Reverse(($key)(index)));
                }
            };
        }
        match self.sort_column {
            SortColumn::Name => {
                sort_indices!(|&index: &usize| self.entries[index].name.to_lowercase())
            }
            SortColumn::Size => sort_indices!(|&index: &usize| self.entries[index].size),
            SortColumn::Compressed => {
                sort_indices!(|&index: &usize| self.entries[index].compressed_size.unwrap_or(0))
            }
            SortColumn::Kind => sort_indices!(|&index: &usize| {
                let entry = &self.entries[index];
                (entry.is_directory, entry.name.to_lowercase())
            }),
        }
        self.entry_view = Some(EntryView {
            search: self.search.clone(),
            column: self.sort_column,
            ascending: self.sort_ascending,
            indices,
        });
    }

    fn begin_rename(&mut self) {
        if self.nested_read_only() {
            return;
        }
        if self.selection.is_empty() {
            self.status = "Bitte zuerst einen Eintrag auswählen.".into();
            return;
        }
        if self.selection.len() > 1 {
            self.status = "Bitte genau einen Eintrag zum Umbenennen auswählen.".into();
            return;
        }
        let Some(path) = self.archive_path.clone() else {
            return;
        };
        match ArchiveFormat::detect(&path) {
            Ok(format) if format.supports_updates() => {}
            Ok(format) => {
                self.status = format!("Umbenennen für {format} wird noch nicht unterstützt.");
                return;
            }
            Err(error) => {
                self.status = format!("Archivformat konnte nicht erkannt werden: {error}");
                return;
            }
        }
        let Some(index) = self.primary_selection() else {
            return;
        };
        let Some(entry) = self.entries.get(index) else {
            return;
        };
        self.rename_from = Some(entry.name.clone());
        self.rename_to = entry.name.trim_end_matches('/').to_string();
        self.rename_error = None;
        self.rename_focus = true;
    }

    fn begin_external_edit(&mut self) {
        if self.nested_read_only() {
            return;
        }
        if self.edit_session.is_some() {
            self.status = "Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into();
            return;
        }
        if self.selection.len() != 1 {
            self.status = "Bitte genau eine Datei zum Bearbeiten auswählen.".into();
            return;
        }
        let Some(archive) = self.archive_path.clone() else {
            self.status = "Bitte zuerst ein Archiv öffnen.".into();
            return;
        };
        match ArchiveFormat::detect(&archive) {
            Ok(format) if format.supports_updates() => {}
            Ok(format) => {
                self.status =
                    format!("Externe Bearbeitung für {format} wird noch nicht unterstützt.");
                return;
            }
            Err(error) => {
                self.status = format!("Archivformat konnte nicht erkannt werden: {error}");
                return;
            }
        }
        let Some(entry) = self
            .primary_selection()
            .and_then(|index| self.entries.get(index))
        else {
            return;
        };
        if entry.is_directory {
            self.status = "Ordner können nicht direkt extern bearbeitet werden.".into();
            return;
        }
        let entry_name = entry.name.clone();
        let password = self.archive_password(&archive).map(str::to_string);

        let result = (|| -> Result<(PathBuf, PathBuf), String> {
            let temp_dir = PathBuf::from(
                create_temp_dir("archivetool-edit-").map_err(|error| error.to_string())?,
            );
            extract_entry_with_password(&archive, &entry_name, &temp_dir, password.as_deref())
                .map_err(|error| error.to_string())?;
            let relative = PathBuf::from(entry_name.replace('\\', "/"));
            let file_path = temp_dir.join(relative);
            if !file_path.is_file() {
                return Err("Der extrahierte Eintrag ist keine Datei.".into());
            }
            open_file(&file_path.to_string_lossy()).map_err(|error| error.to_string())?;
            Ok((temp_dir, file_path))
        })();

        match result {
            Ok((temp_dir, file_path)) => {
                let metadata = std::fs::metadata(&file_path).ok();
                self.edit_session = Some(EditSession {
                    archive_path: archive,
                    entry_name: entry_name.clone(),
                    temp_dir,
                    file_path,
                    original_size: metadata.as_ref().map_or(0, |metadata| metadata.len()),
                    original_modified: metadata.and_then(|metadata| metadata.modified().ok()),
                    error: None,
                });
                self.status = format!("Extern zum Bearbeiten geöffnet: {entry_name}");
            }
            Err(error) => {
                self.status = format!("Datei konnte nicht extern geöffnet werden: {error}");
                // Bei einem fehlgeschlagenen Editorstart bleiben temporäre
                // Dateien bewusst erhalten, damit keine Daten verloren gehen.
            }
        }
    }

    fn apply_external_edit(&mut self) {
        let Some(session) = self.edit_session.as_ref() else {
            return;
        };
        match replace_entry_in_archive(
            &session.archive_path,
            &session.entry_name,
            &session.file_path,
        ) {
            Ok(_) => {
                let entry_name = session.entry_name.clone();
                let temp_dir = session.temp_dir.clone();
                self.edit_session = None;
                let _ = std::fs::remove_dir_all(temp_dir);
                self.reload();
                self.status = format!("Änderung übernommen: {entry_name}");
            }
            Err(error) => {
                if let Some(session) = self.edit_session.as_mut() {
                    session.error = Some(error.to_string());
                }
            }
        }
    }

    fn discard_external_edit(&mut self) {
        if let Some(session) = self.edit_session.take() {
            let _ = std::fs::remove_dir_all(session.temp_dir);
            self.status = format!("Temporäre Änderung verworfen: {}", session.entry_name);
        }
    }

    fn perform_rename(&mut self) {
        if self.nested_read_only() {
            return;
        }
        if self.edit_session.is_some() {
            self.rename_error =
                Some("Bitte zuerst die offene Bearbeitung übernehmen oder verwerfen.".into());
            return;
        }
        let Some(archive) = self.archive_path.clone() else {
            return;
        };
        let Some(from) = self.rename_from.clone() else {
            return;
        };
        let target = self.rename_to.trim().trim_end_matches('/').to_string();
        if target.is_empty() {
            self.rename_error = Some("Bitte einen neuen Namen angeben.".into());
            return;
        }
        if target == from.trim_end_matches('/') {
            self.rename_from = None;
            return;
        }

        match rename_entry_in_archive(&archive, &from, &target) {
            Ok(report) => {
                self.reload();
                self.selection.clear();
                self.anchor = None;
                self.rename_from = None;
                self.rename_error = None;
                self.status = format!("Umbenannt: {} Einträge", report.renamed);
            }
            Err(error) => self.rename_error = Some(error.to_string()),
        }
    }

    fn total_size(&self) -> u64 {
        self.entries_size
    }

    fn selection_size(&self) -> u64 {
        self.selection
            .iter()
            .filter_map(|index| self.entries.get(*index))
            .map(|entry| entry.size)
            .sum()
    }

    /// Dateiname des geöffneten Archivs.
    fn archive_name(&self) -> Option<&str> {
        self.archive_path
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
    }

    fn ribbon(&mut self, ctx: &egui::Context) {
        let (background, border, muted, group_fill) = if self.dark_mode {
            (
                egui::Color32::from_rgb(0x23, 0x25, 0x2A),
                egui::Color32::from_rgb(0x36, 0x39, 0x40),
                egui::Color32::from_rgb(0x9A, 0xA0, 0xAB),
                egui::Color32::from_rgb(0x2E, 0x31, 0x38),
            )
        } else {
            (
                egui::Color32::from_rgb(0xF7, 0xF8, 0xFA),
                egui::Color32::from_rgb(0xE1, 0xE4, 0xEA),
                egui::Color32::from_rgb(0x5E, 0x66, 0x72),
                egui::Color32::from_rgb(0xF0, 0xF2, 0xF6),
            )
        };

        egui::TopBottomPanel::top("ribbon")
            .frame(
                egui::Frame::new()
                    .fill(background)
                    .inner_margin(egui::Margin {
                        left: 14,
                        right: 14,
                        top: 10,
                        bottom: 8,
                    })
                    .stroke(egui::Stroke::new(1.0_f32, border)),
            )
            .show(ctx, |ui| {
                // Flaches Toolbar: Schaltflächen bleiben bis zum Hover transparent,
                // auch im deaktivierten Zustand.
                ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                ui.visuals_mut().widgets.noninteractive.weak_bg_fill = egui::Color32::TRANSPARENT;
                ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::NONE;
                ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
                ui.visuals_mut().disabled_alpha = 0.85;

                ui.horizontal(|ui| {
                    let (logo, _) =
                        ui.allocate_exact_size(egui::vec2(34.0, 34.0), egui::Sense::hover());
                    if let Some(texture) = &self.icons.logo {
                        ui.painter().image(
                            texture.id(),
                            logo,
                            egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    }

                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("ArchiveTool").size(16.0).strong());
                        ui.label(
                            egui::RichText::new(
                                self.archive_name().unwrap_or("Kein Archiv geöffnet"),
                            )
                            .size(10.5)
                            .color(muted),
                        );
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (theme_icon, theme_fallback) = if self.dark_mode {
                            (ICON_MOON, "☾")
                        } else {
                            (ICON_THEME, "☀")
                        };
                        if icon_button(
                            ui,
                            &self.icons,
                            theme_icon,
                            theme_fallback,
                            "Darstellung wechseln",
                        )
                        .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                        }
                        ui.add_space(8.0);
                        egui::Frame::new()
                            .fill(group_fill)
                            .corner_radius(egui::CornerRadius::same(15))
                            .inner_margin(egui::Margin {
                                left: 11,
                                right: 8,
                                top: 3,
                                bottom: 3,
                            })
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(self.icons.glyph(ICON_SEARCH, "⌕"))
                                            .font(self.icons.font(13.0))
                                            .color(muted),
                                    );
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.search)
                                            .frame(false)
                                            .hint_text("Im Archiv suchen …")
                                            .desired_width(210.0),
                                    );
                                });
                            });
                    });
                });

                ui.add_space(4.0);

                let archive_open = self.archive_path.is_some();
                let archive_editable = archive_open && self.nested_archives.is_empty();
                let has_selection = !self.selection.is_empty() && archive_editable;
                let single_selection = self.selection.len() == 1 && archive_editable;

                ui.with_layout(
                    egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        ui.spacing_mut().item_spacing.y = 6.0;

                        toolbar_group(ui, group_fill, border, |ui| {
                            if toolbar_button(ui, &self.icons, ICON_OPEN, "📂", "Öffnen", true)
                                .clicked()
                            {
                                self.open_archive();
                            }
                            if toolbar_button(ui, &self.icons, ICON_CREATE, "＋", "Erstellen", true)
                                .clicked()
                            {
                                self.open_create_archive_window();
                            }
                        });

                        toolbar_group(ui, group_fill, border, |ui| {
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_FILE,
                                "📄",
                                "Datei hinzufügen",
                                archive_editable,
                            )
                            .clicked()
                            {
                                self.add_files();
                            }
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_ADD,
                                "＋",
                                "Ordner",
                                archive_editable,
                            )
                            .clicked()
                            {
                                self.add_folder();
                            }
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_EXTRACT,
                                "⬇",
                                "Entpacken",
                                archive_open,
                            )
                            .clicked()
                            {
                                self.extract_selected();
                            }
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_EDIT,
                                "✎",
                                "Extern bearbeiten",
                                single_selection,
                            )
                            .clicked()
                            {
                                self.begin_external_edit();
                            }
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_RENAME,
                                "✎",
                                "Umbenennen",
                                single_selection,
                            )
                            .clicked()
                            {
                                self.begin_rename();
                            }
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_DELETE,
                                "🗑",
                                "Löschen",
                                has_selection,
                            )
                            .clicked()
                            {
                                self.request_delete();
                            }
                        });

                        toolbar_group(ui, group_fill, border, |ui| {
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_TEST,
                                "✓",
                                "Testen",
                                archive_open,
                            )
                            .clicked()
                            {
                                self.run_test();
                            }
                            if toolbar_button(
                                ui,
                                &self.icons,
                                ICON_PROPERTIES,
                                "ℹ",
                                "Eigenschaften",
                                archive_open,
                            )
                            .clicked()
                            {
                                self.show_properties = true;
                            }
                            #[cfg(windows)]
                            if toolbar_button(ui, &self.icons, ICON_FOLDER, "📁", "Explorer", true)
                                .clicked()
                            {
                                self.open_explorer_window();
                            }
                        });
                    },
                );
            });
    }

    fn sidebar(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("navigation")
            .resizable(false)
            .exact_width(205.0)
            .show(ctx, |ui| {
                ui.add_space(18.0);
                ui.label(
                    egui::RichText::new("ARBEITSBEREICH")
                        .size(11.0)
                        .weak()
                        .strong(),
                );
                ui.add_space(8.0);
                let _ = nav_item(ui, &self.icons, ICON_FOLDER, "▣", "Archiv", true);
                ui.add_space(22.0);
                ui.label(
                    egui::RichText::new("ARCHIVINFORMATIONEN")
                        .size(11.0)
                        .weak()
                        .strong(),
                );
                ui.add_space(10.0);

                if let Some(name) = self.archive_name() {
                    ui.label(egui::RichText::new("DATEI").size(10.0).weak());
                    ui.label(name);
                    ui.add_space(12.0);
                    ui.label(egui::RichText::new("INHALT").size(10.0).weak());
                    ui.label(format!("{} Einträge", self.entries.len()));
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new("GESAMTGRÖSSE").size(10.0).weak());
                    ui.label(format_bytes_compact(self.total_size()));

                    if !self.selection.is_empty() {
                        ui.add_space(12.0);
                        ui.label(egui::RichText::new("AUSWAHL").size(10.0).weak());
                        ui.label(format!(
                            "{} Einträge · {}",
                            self.selection.len(),
                            format_bytes_compact(self.selection_size())
                        ));
                    }
                } else {
                    ui.label("Noch kein Archiv geöffnet.");
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.separator();
                    ui.label(egui::RichText::new("ArchiveTool 0.2.0").weak().small());
                });
            });
    }

    fn status_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(30.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new("●").color(egui::Color32::from_rgb(70, 180, 120)));
                    ui.label(if self.status.is_empty() {
                        "Bereit".to_string()
                    } else {
                        self.status.clone()
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.selection.is_empty() {
                            ui.label(format!("{} Elemente", self.entries.len()));
                        } else {
                            ui.label(format!(
                                "{} von {} ausgewählt",
                                self.selection.len(),
                                self.entries.len()
                            ));
                        }
                        ui.add_space(8.0);
                    });
                });
            });
    }

    fn content(&mut self, ctx: &egui::Context) {
        self.update_entry_view();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if !self.nested_archives.is_empty() && ui.button("← Zurück").clicked() {
                    self.leave_nested_archive();
                }
                ui.heading("Archivinhalt");
                if let Some(name) = self.archive_name() {
                    ui.label(egui::RichText::new(name).weak());
                }
                if !self.nested_archives.is_empty() {
                    ui.label(egui::RichText::new("Nur Lesezugriff").weak());
                }
            });
            ui.add_space(8.0);

            if self.archive_path.is_none() {
                ui.add_space(60.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(self.icons.glyph(ICON_FOLDER, "📂"))
                            .font(self.icons.font(46.0))
                            .color(ACCENT.gamma_multiply(0.85)),
                    );
                    ui.add_space(6.0);
                    ui.heading(egui::RichText::new("Kein Archiv geöffnet").size(24.0));
                    ui.add_space(6.0);
                    ui.label("Öffne ein ZIP-, 7z-, ISO-, TAR-, CPIO- oder CAB-Archiv, um dessen Inhalt anzuzeigen.");
                    ui.add_space(18.0);
                    if inline_button(ui, &self.icons, ICON_OPEN, "📂", "Archiv öffnen").clicked()
                    {
                        self.open_archive();
                    }
                    ui.add_space(6.0);
                    if inline_button(ui, &self.icons, ICON_CREATE, "＋", "Neues Archiv erstellen").clicked()
                    {
                        self.open_create_archive_window();
                    }
                });
                return;
            }

            egui::Frame::group(ui.style())
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    egui::ScrollArea::both()
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            egui::Grid::new("archive_entries")
                                .num_columns(4)
                                .striped(true)
                                .min_col_width(70.0)
                                .show(ui, |ui| {
                                    let mut sort_click = None;
                                    let mut clicked = None;
                                    let mut row_action = None;

                                    if sort_header(
                                        ui,
                                        "Name",
                                        SortColumn::Name,
                                        self.sort_column,
                                        self.sort_ascending,
                                    ) {
                                        sort_click = Some(SortColumn::Name);
                                    }
                                    if sort_header(
                                        ui,
                                        "Größe",
                                        SortColumn::Size,
                                        self.sort_column,
                                        self.sort_ascending,
                                    ) {
                                        sort_click = Some(SortColumn::Size);
                                    }
                                    if sort_header(
                                        ui,
                                        "Komprimiert",
                                        SortColumn::Compressed,
                                        self.sort_column,
                                        self.sort_ascending,
                                    ) {
                                        sort_click = Some(SortColumn::Compressed);
                                    }
                                    if sort_header(
                                        ui,
                                        "Typ",
                                        SortColumn::Kind,
                                        self.sort_column,
                                        self.sort_ascending,
                                    ) {
                                        sort_click = Some(SortColumn::Kind);
                                    }
                                    ui.end_row();

                                    for &index in &self.entry_view.as_ref().unwrap().indices {
                                        let entry = &self.entries[index];
                                        let selected = self.selection.contains(&index);
                                        let (icon, fallback) = if entry.is_directory {
                                            (ICON_FOLDER, "📁")
                                        } else {
                                            (ICON_FILE, "📄")
                                        };

                                        let mut job = egui::text::LayoutJob::default();
                                        job.append(
                                            &self.icons.glyph(icon, fallback),
                                            0.0,
                                            egui::TextFormat {
                                                font_id: self.icons.font(15.0),
                                                color: if entry.is_directory {
                                                    ACCENT
                                                } else {
                                                    ui.visuals().weak_text_color()
                                                },
                                                valign: egui::Align::Center,
                                                ..Default::default()
                                            },
                                        );
                                        job.append(
                                            "   ",
                                            0.0,
                                            egui::TextFormat {
                                                font_id: egui::FontId::proportional(13.0),
                                                ..Default::default()
                                            },
                                        );
                                        job.append(
                                            &entry.name,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: egui::FontId::proportional(13.0),
                                                color: ui.visuals().text_color(),
                                                valign: egui::Align::Center,
                                                ..Default::default()
                                            },
                                        );

                                        let response = ui
                                            .selectable_label(selected, job)
                                            .on_hover_text(entry.name.clone());
                                        response.context_menu(|ui| {
                                            if !entry.is_directory && is_archive_name(&entry.name)
                                                && ui.button("Archiv öffnen").clicked()
                                            {
                                                row_action = Some((RowAction::OpenNested, index));
                                                ui.close();
                                            }
                                            if ui.button("Entpacken").clicked() {
                                                row_action = Some((RowAction::Extract, index));
                                                ui.close();
                                            }
                                            if ui.button("Extern bearbeiten").clicked() {
                                                row_action = Some((RowAction::Edit, index));
                                                ui.close();
                                            }
                                            let rename_allowed =
                                                !selected || self.selection.len() == 1;
                                            if ui
                                                .add_enabled(
                                                    rename_allowed,
                                                    egui::Button::new("Umbenennen"),
                                                )
                                                .clicked()
                                            {
                                                row_action = Some((RowAction::Rename, index));
                                                ui.close();
                                            }
                                            if ui.button("Löschen").clicked() {
                                                row_action = Some((RowAction::Delete, index));
                                                ui.close();
                                            }
                                            ui.separator();
                                            if ui.button("Eigenschaften").clicked() {
                                                row_action = Some((RowAction::Properties, index));
                                                ui.close();
                                            }
                                        });
                                        let size = ui.add(egui::Label::new(format_bytes_compact(entry.size)).sense(egui::Sense::click()));
                                        let compressed = ui.add(egui::Label::new(
                                            entry.compressed_size.map(format_bytes_compact).unwrap_or_else(|| "–".to_string()),
                                        ).sense(egui::Sense::click()));
                                        let kind = ui.add(egui::Label::new(if entry.is_directory { "Ordner" } else { "Datei" }).sense(egui::Sense::click()));
                                        let response = response.union(size).union(compressed).union(kind);
                                        if response.double_clicked() && !entry.is_directory && is_archive_name(&entry.name) {
                                            row_action = Some((RowAction::OpenNested, index));
                                        } else if response.clicked() {
                                            let (shift, toggle) = ui.input(|input| {
                                                (
                                                    input.modifiers.shift,
                                                    input.modifiers.command || input.modifiers.ctrl,
                                                )
                                            });
                                            let kind = if shift {
                                                ClickKind::Range
                                            } else if toggle {
                                                ClickKind::Toggle
                                            } else {
                                                ClickKind::Single
                                            };
                                            clicked = Some((index, kind));
                                        }
                                        ui.end_row();
                                    }

                                    if let Some(column) = sort_click {
                                        if self.sort_column == column {
                                            self.sort_ascending = !self.sort_ascending;
                                        } else {
                                            self.sort_column = column;
                                            self.sort_ascending = true;
                                        }
                                    }
                                    if let Some((index, kind)) = clicked {
                                        self.apply_click(index, kind);
                                    }
                                    if let Some((action, index)) = row_action {
                                        if !self.selection.contains(&index) {
                                            self.apply_click(index, ClickKind::Single);
                                        }
                                        match action {
                                            RowAction::OpenNested => self.open_nested_archive(index),
                                            RowAction::Extract => self.extract_selected(),
                                            RowAction::Edit => self.begin_external_edit(),
                                            RowAction::Rename => self.begin_rename(),
                                            RowAction::Delete => self.request_delete(),
                                            RowAction::Properties => self.show_properties = true,
                                        }
                                    }
                                });
                        });
                });

            if let Some(entry) = self
                .primary_selection()
                .and_then(|index| self.entries.get(index))
            {
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if self.selection.len() > 1 {
                        ui.label(egui::RichText::new("Auswahl:").weak());
                        ui.label(format!("{} Einträge", self.selection.len()));
                        ui.separator();
                    }
                    ui.label(egui::RichText::new("Zuletzt gewählt:").weak());
                    ui.label(&entry.name);
                });
            }
        });
    }

    fn delete_dialog(&mut self, ctx: &egui::Context) {
        if !self.confirm_delete {
            return;
        }

        let names = self.selected_names();
        let mut confirmed = false;
        let mut cancelled = false;

        egui::Window::new("Einträge löschen")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!(
                    "{} Einträge werden aus dem Archiv entfernt.",
                    names.len()
                ));
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for name in &names {
                            ui.label(egui::RichText::new(name).small());
                        }
                    });
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Das Archiv wird neu aufgebaut. Das Original bleibt erhalten, bis die neue Datei geprüft wurde.",
                    )
                    .weak()
                    .small(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if filled_button(ui, "Löschen", egui::Color32::from_rgb(0xC4, 0x2B, 0x1C))
                        .clicked()
                    {
                        confirmed = true;
                    }
                    if ui.button("Abbrechen").clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            self.confirm_delete = false;
            self.perform_delete();
        } else if cancelled {
            self.confirm_delete = false;
        }
    }

    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(from) = self.rename_from.clone() else {
            return;
        };

        let mut confirmed = false;
        let mut cancelled = false;

        egui::Window::new("Eintrag umbenennen")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(egui::RichText::new("Bisher").weak().small());
                ui.label(&from);
                ui.add_space(8.0);
                ui.label(egui::RichText::new("Neuer Name").weak().small());
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.rename_to)
                        .desired_width(360.0)
                        .hint_text("Name im Archiv"),
                );
                if std::mem::take(&mut self.rename_focus) {
                    response.request_focus();
                }
                if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
                    confirmed = true;
                }
                if let Some(error) = &self.rename_error {
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(error)
                            .color(egui::Color32::from_rgb(0xC4, 0x2B, 0x1C))
                            .small(),
                    );
                }
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(
                        "Verzeichnisse werden mit allen enthaltenen Einträgen umbenannt. Das Archiv wird neu aufgebaut und vor dem Ersetzen geprüft.",
                    )
                    .weak()
                    .small(),
                );
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if filled_button(ui, "Umbenennen", ACCENT).clicked() {
                        confirmed = true;
                    }
                    if ui.button("Abbrechen").clicked() {
                        cancelled = true;
                    }
                });
            });

        if confirmed {
            self.perform_rename();
        } else if cancelled {
            self.rename_from = None;
            self.rename_error = None;
        }
    }

    fn properties_window(&mut self, ctx: &egui::Context) {
        if !self.show_properties {
            return;
        }

        let mut rows: Vec<(String, String)> = Vec::new();
        if let Some(path) = &self.archive_path {
            rows.push(("Pfad".into(), path.display().to_string()));
            if let Ok(metadata) = std::fs::metadata(path) {
                rows.push(("Dateigröße".into(), format_bytes_compact(metadata.len())));
            }
            if let Ok(format) = ArchiveFormat::detect(path) {
                rows.push(("Format".into(), format.to_string()));
            }
        }
        rows.push(("Einträge".into(), self.entries.len().to_string()));
        rows.push((
            "Gesamtgröße".into(),
            format_bytes_compact(self.total_size()),
        ));
        let compressed: u64 = self
            .entries
            .iter()
            .filter_map(|entry| entry.compressed_size)
            .sum();
        let has_compressed = self
            .entries
            .iter()
            .any(|entry| entry.compressed_size.is_some());
        rows.push((
            "Komprimiert".into(),
            if has_compressed {
                format_bytes_compact(compressed)
            } else {
                "–".to_string()
            },
        ));
        rows.push(("Auswahl".into(), self.selection.len().to_string()));

        let selected = self
            .primary_selection()
            .and_then(|index| self.entries.get(index))
            .cloned();

        let mut close = false;
        egui::Window::new("Eigenschaften")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Grid::new("properties_grid")
                    .num_columns(2)
                    .spacing([18.0, 6.0])
                    .show(ui, |ui| {
                        for (label, value) in &rows {
                            ui.label(egui::RichText::new(label).weak());
                            ui.label(value);
                            ui.end_row();
                        }
                    });

                if let Some(entry) = &selected {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new("GEWÄHLTER EINTRAG").size(10.0).weak());
                    ui.add_space(4.0);
                    ui.label(&entry.name);
                    ui.label(format!(
                        "{} · {}",
                        if entry.is_directory {
                            "Ordner"
                        } else {
                            "Datei"
                        },
                        format_bytes_compact(entry.size)
                    ));
                }

                ui.add_space(10.0);
                if ui.button("Schließen").clicked() {
                    close = true;
                }
            });

        if close {
            self.show_properties = false;
        }
    }

    fn report_window(&mut self, ctx: &egui::Context) {
        let Some(report) = self.report.clone() else {
            return;
        };

        let mut close = false;
        egui::Window::new(&report.title)
            .collapsible(false)
            .resizable(true)
            .show(ctx, |ui| {
                ui.label(&report.summary);
                ui.add_space(6.0);
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for detail in &report.details {
                            ui.label(egui::RichText::new(detail).small());
                        }
                    });
                ui.add_space(10.0);
                if ui.button("Schließen").clicked() {
                    close = true;
                }
            });

        if close {
            self.report = None;
        }
    }

    fn edit_session_window(&mut self, ctx: &egui::Context) {
        let Some(session) = self.edit_session.as_ref() else {
            return;
        };
        let entry_name = session.entry_name.clone();
        let original_size = session.original_size;
        let original_modified = session.original_modified;
        let file_path = session.file_path.clone();
        let error = session.error.clone();
        let metadata = std::fs::metadata(&file_path).ok();
        let changed = metadata.as_ref().is_some_and(|metadata| {
            metadata.len() != original_size || metadata.modified().ok() != original_modified
        });

        let mut apply = false;
        let mut discard = false;
        egui::Window::new("Externe Bearbeitung")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(format!("Eintrag: {entry_name}"));
                ui.add_space(6.0);
                ui.label("Die Datei ist in deinem externen Editor geöffnet.");
                ui.label("Speichere dort und übernimm die Änderung anschließend bewusst.");
                ui.add_space(6.0);
                ui.label(if changed {
                    "Änderung erkannt und bereit zur Übernahme."
                } else {
                    "Noch keine Änderung erkannt. Nach dem Speichern hier erneut prüfen."
                });
                if let Some(error) = &error {
                    ui.add_space(4.0);
                    ui.colored_label(egui::Color32::from_rgb(0xC4, 0x2B, 0x1C), error);
                }
                ui.add_space(10.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(changed, egui::Button::new("Änderung übernehmen"))
                        .clicked()
                    {
                        apply = true;
                    }
                    if ui.button("Änderung verwerfen").clicked() {
                        discard = true;
                    }
                });
            });

        if apply {
            self.apply_external_edit();
        } else if discard {
            self.discard_external_edit();
        }
    }

    fn close_edit_warning(&mut self, ctx: &egui::Context) {
        if !self.confirm_close_edit {
            return;
        }
        let temp_path = self
            .edit_session
            .as_ref()
            .map(|session| session.file_path.display().to_string())
            .unwrap_or_default();
        let mut close = false;
        let mut stay = false;
        egui::Window::new("Bearbeitung noch offen")
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label("Die Datei wurde noch nicht ins Archiv übernommen.");
                ui.label("Die temporäre Datei bleibt erhalten:");
                ui.label(egui::RichText::new(&temp_path).small().monospace());
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Schließen und Datei behalten").clicked() {
                        close = true;
                    }
                    if ui.button("Weiter bearbeiten").clicked() {
                        stay = true;
                    }
                });
            });
        if close {
            self.confirm_close_edit = false;
            self.allow_close = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if stay {
            self.confirm_close_edit = false;
        }
    }
}

impl eframe::App for ArchiveApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let close_requested = ctx.input(|input| input.viewport().close_requested());
        if close_requested && self.edit_session.is_some() && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close_edit = true;
        }
        let (dropped, hovering_files) = ctx.input(|input| {
            (
                input
                    .raw
                    .dropped_files
                    .iter()
                    .filter_map(|file| file.path.clone())
                    .collect::<Vec<_>>(),
                !input.raw.hovered_files.is_empty(),
            )
        });
        if !dropped.is_empty() {
            self.handle_dropped_files(dropped);
        }

        apply_theme(ctx, self.dark_mode);
        self.ribbon(ctx);
        self.sidebar(ctx);
        self.status_bar(ctx);
        self.content(ctx);
        self.delete_dialog(ctx);
        self.rename_dialog(ctx);
        self.properties_window(ctx);
        self.report_window(ctx);
        self.edit_session_window(ctx);
        self.create_archive_window(ctx);
        self.password_prompt_window(ctx);
        #[cfg(windows)]
        self.explorer_window(ctx);
        self.close_edit_warning(ctx);

        if hovering_files {
            egui::Area::new(egui::Id::new("file_drop_overlay"))
                .order(egui::Order::Foreground)
                .fixed_pos(ctx.content_rect().center() - egui::vec2(190.0, 42.0))
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style())
                        .fill(ACCENT)
                        .inner_margin(egui::Margin::symmetric(20, 14))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(if self.archive_path.is_some() {
                                    "Dateien/Ordner hinzufügen · Archiv öffnen"
                                } else {
                                    "Archiv öffnen"
                                })
                                .color(egui::Color32::WHITE)
                                .strong(),
                            );
                        });
                });
        }
    }
}

fn is_archive_name(name: &str) -> bool {
    let path = std::path::Path::new(name);
    TarCompression::from_path(path).is_some()
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| {
                ["zip", "7z", "iso", "cpio", "cab"]
                    .iter()
                    .any(|supported| ext.eq_ignore_ascii_case(supported))
            })
}

fn create_output_path(path: &std::path::Path, format: CreateFormat) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    // Längere Endungen zuerst prüfen, damit etwa .tar.gz vollständig ersetzt wird.
    for extension in [
        "tar.bz2", "tar.lz4", "tar.zst", "tar.gz", "tar.xz", "zip", "7z", "tar",
    ] {
        let suffix = format!(".{extension}");
        if lower.ends_with(&suffix) {
            let stem = &name[..name.len() - suffix.len()];
            return Some(path.with_file_name(format!("{stem}.{}", format.extension())));
        }
    }
    if path.extension().is_none() {
        Some(path.with_file_name(format!("{name}.{}", format.extension())))
    } else {
        None
    }
}

fn update_create_extension(window: &mut CreateArchiveWindow) {
    let path = PathBuf::from(window.output.trim());
    if let Some(updated) = create_output_path(&path, window.format) {
        window.output = updated.display().to_string();
    }
}

/// Sortierbare Spaltenüberschrift mit Richtungspfeil.
fn sort_header(
    ui: &mut egui::Ui,
    label: &str,
    column: SortColumn,
    current: SortColumn,
    ascending: bool,
) -> bool {
    let marker = if column == current {
        if ascending { " (auf)" } else { " (ab)" }
    } else {
        ""
    };
    ui.add(egui::Button::new(egui::RichText::new(format!("{label}{marker}")).strong()).frame(false))
        .on_hover_text("Nach dieser Spalte sortieren")
        .clicked()
}

/// Setzt die Farben und Rundungen im Stil eines modernen Office-Themes.
fn apply_theme(ctx: &egui::Context, dark: bool) {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = if dark {
        egui::Color32::from_rgb(0x1B, 0x1D, 0x21)
    } else {
        egui::Color32::from_rgb(0xFA, 0xFB, 0xFC)
    };
    visuals.window_fill = if dark {
        egui::Color32::from_rgb(0x25, 0x27, 0x2C)
    } else {
        egui::Color32::from_rgb(0xFF, 0xFF, 0xFF)
    };
    visuals.extreme_bg_color = if dark {
        egui::Color32::from_rgb(0x2A, 0x2D, 0x33)
    } else {
        egui::Color32::from_rgb(0xFF, 0xFF, 0xFF)
    };
    visuals.selection.bg_fill = ACCENT.gamma_multiply(0.55);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);

    // Hover und Aktiv nutzen dieselbe ruhige Accent-Fläche wie das Ribbon.
    // Ohne Rahmen und ohne Expansion entsteht kein Schatten bzw. Ring um die
    // Schaltflächen.
    let hover_fill = if dark {
        ACCENT.gamma_multiply(0.30)
    } else {
        ACCENT.gamma_multiply(0.16)
    };
    let active_fill = if dark {
        ACCENT.gamma_multiply(0.42)
    } else {
        ACCENT.gamma_multiply(0.24)
    };

    for widget in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.active,
        &mut visuals.widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(6);
        widget.expansion = 0.0;
        widget.bg_stroke = egui::Stroke::NONE;
    }
    visuals.widgets.hovered.weak_bg_fill = hover_fill;
    visuals.widgets.active.weak_bg_fill = active_fill;

    ctx.set_visuals(visuals);

    ctx.style_mut(|style| {
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);
    });
}

/// Werkzeugschaltfläche der oberen Leiste: Symbol über kompakter Beschriftung.
fn toolbar_button(
    ui: &mut egui::Ui,
    icons: &Icons,
    codepoint: u32,
    fallback: &'static str,
    label: &str,
    enabled: bool,
) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let color = ui.visuals().text_color();
        let icon = icons.family.as_ref().map(|_| {
            ui.fonts_mut(|fonts| {
                fonts.layout_no_wrap(icons.glyph(codepoint, fallback), icons.font(20.0), color)
            })
        });
        let caption = ui.fonts_mut(|fonts| {
            fonts.layout_no_wrap(label.to_owned(), egui::FontId::proportional(12.0), color)
        });
        let icon_width = icon.as_ref().map_or(24.0, |icon| icon.size().x);
        let width = icon_width.max(caption.size().x).max(44.0) + 18.0;
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(width, 54.0), egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let fill = if response.is_pointer_button_down_on() {
                ui.visuals().widgets.active.weak_bg_fill
            } else if response.hovered() {
                ui.visuals().widgets.hovered.weak_bg_fill
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, 7, fill);
            let label_pos = egui::pos2(
                rect.center().x - caption.size().x / 2.0,
                rect.bottom() - caption.size().y - 5.0,
            );
            if let Some(icon) = icon {
                let icon_pos = egui::pos2(rect.center().x - icon.size().x / 2.0, rect.top() + 5.0);
                ui.painter().galley(icon_pos, icon, color);
            } else {
                paint_toolbar_icon(
                    ui.painter(),
                    egui::pos2(rect.center().x, rect.top() + 15.0),
                    codepoint,
                    color,
                );
            }
            ui.painter().galley(label_pos, caption, color);
        }
        response.on_hover_text(label)
    })
    .inner
}

/// Zeichnet einfache Symbole, wenn keine passende Symbolschrift installiert ist.
fn paint_toolbar_icon(
    painter: &egui::Painter,
    center: egui::Pos2,
    codepoint: u32,
    color: egui::Color32,
) {
    let stroke = egui::Stroke::new(1.6_f32, color);
    let point = |x: f32, y: f32| center + egui::vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ));
    };
    match codepoint {
        ICON_FOLDER | ICON_OPEN | ICON_ADD => {
            line(&[
                (-10.0, 7.0),
                (-10.0, -7.0),
                (-3.0, -7.0),
                (0.0, -4.0),
                (9.0, -4.0),
            ]);
            line(&[
                (-10.0, 7.0),
                (8.0, 7.0),
                (11.0, -1.0),
                (-6.0, -1.0),
                (-10.0, 7.0),
            ]);
            if codepoint == ICON_ADD {
                line(&[(1.0, -10.0), (1.0, -4.0)]);
                line(&[(-2.0, -7.0), (4.0, -7.0)]);
            }
        }
        ICON_FILE => {
            line(&[
                (-7.0, 9.0),
                (-7.0, -9.0),
                (2.0, -9.0),
                (8.0, -3.0),
                (8.0, 9.0),
                (-7.0, 9.0),
            ]);
            line(&[(2.0, -9.0), (2.0, -3.0), (8.0, -3.0)]);
        }
        ICON_CREATE => {
            line(&[(-8.0, 0.0), (8.0, 0.0)]);
            line(&[(0.0, -8.0), (0.0, 8.0)]);
        }
        ICON_EXTRACT => {
            line(&[(0.0, -9.0), (0.0, 4.0)]);
            line(&[(-5.0, -1.0), (0.0, 4.0), (5.0, -1.0)]);
            line(&[(-9.0, 4.0), (-9.0, 9.0), (9.0, 9.0), (9.0, 4.0)]);
        }
        ICON_EDIT | ICON_RENAME => {
            line(&[
                (-9.0, 9.0),
                (-7.0, 3.0),
                (5.0, -9.0),
                (9.0, -5.0),
                (-3.0, 7.0),
                (-9.0, 9.0),
            ]);
            line(&[(2.0, -6.0), (6.0, -2.0)]);
        }
        ICON_DELETE => {
            line(&[(-7.0, -5.0), (-6.0, 9.0), (6.0, 9.0), (7.0, -5.0)]);
            line(&[(-10.0, -6.0), (10.0, -6.0)]);
            line(&[(-4.0, -6.0), (-3.0, -9.0), (3.0, -9.0), (4.0, -6.0)]);
        }
        ICON_TEST | ICON_PROPERTIES => {
            painter.circle_stroke(center, 9.0, stroke);
            if codepoint == ICON_TEST {
                line(&[(-5.0, 0.0), (-1.0, 4.0), (5.0, -4.0)]);
            } else {
                line(&[(0.0, -1.0), (0.0, 5.0)]);
                painter.circle_filled(point(0.0, -5.0), 1.0, color);
            }
        }
        _ => {}
    }
}

/// Kleine quadratische Symbolschaltfläche.
fn icon_button(
    ui: &mut egui::Ui,
    icons: &Icons,
    codepoint: u32,
    fallback: &'static str,
    tooltip: &str,
) -> egui::Response {
    ui.add(
        egui::Button::new(
            egui::RichText::new(icons.glyph(codepoint, fallback)).font(icons.font(15.0)),
        )
        .min_size(egui::vec2(30.0, 30.0))
        .corner_radius(6),
    )
    .on_hover_text(tooltip)
}

/// Schaltfläche mit Symbol und Beschriftung nebeneinander.
fn inline_button(
    ui: &mut egui::Ui,
    icons: &Icons,
    codepoint: u32,
    fallback: &'static str,
    label: &str,
) -> egui::Response {
    let color = ui.visuals().text_color();
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &icons.glyph(codepoint, fallback),
        0.0,
        egui::TextFormat {
            font_id: icons.font(15.0),
            color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    job.append(
        "   ",
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            color,
            ..Default::default()
        },
    );
    job.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            color,
            valign: egui::Align::Center,
            ..Default::default()
        },
    );

    ui.add(
        egui::Button::new(job)
            .min_size(egui::vec2(180.0, 40.0))
            .corner_radius(7),
    )
}

/// Gefüllte Schaltfläche mit eigenem Hover- und Aktiv-Ton. Der Rahmen der
/// Standard-Schaltfläche entfällt, die Rückmeldung kommt allein über die Farbe.
fn filled_button(ui: &mut egui::Ui, label: &str, fill: egui::Color32) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        widgets.inactive.weak_bg_fill = fill;
        widgets.hovered.weak_bg_fill = fill.gamma_multiply(1.12);
        widgets.active.weak_bg_fill = fill.gamma_multiply(0.90);
        ui.add(egui::Button::new(
            egui::RichText::new(label).color(egui::Color32::WHITE),
        ))
    })
    .inner
}

/// Fasst Werkzeugschaltflächen in einer abgerundeten Gruppe zusammen.
fn toolbar_group(
    ui: &mut egui::Ui,
    fill: egui::Color32,
    border: egui::Color32,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin {
            left: 5,
            right: 5,
            top: 5,
            bottom: 5,
        })
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            ui.horizontal_top(|ui| {
                ui.set_height(54.0);
                add_contents(ui);
            });
        });
}

/// Navigationseintrag in der Seitenleiste.
fn nav_item(
    ui: &mut egui::Ui,
    icons: &Icons,
    codepoint: u32,
    fallback: &'static str,
    label: &str,
    active: bool,
) -> egui::Response {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        &icons.glyph(codepoint, fallback),
        0.0,
        egui::TextFormat {
            font_id: icons.font(15.0),
            color: if active {
                ACCENT
            } else {
                ui.visuals().text_color()
            },
            valign: egui::Align::Center,
            ..Default::default()
        },
    );
    job.append(
        "   ",
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            ..Default::default()
        },
    );
    job.append(
        label,
        0.0,
        egui::TextFormat {
            font_id: egui::FontId::proportional(13.0),
            color: ui.visuals().text_color(),
            valign: egui::Align::Center,
            ..Default::default()
        },
    );

    ui.selectable_label(active, job)
}

#[cfg(test)]
mod entry_view_tests {
    use super::*;

    fn entry(name: &str, size: u64) -> ArchiveEntry {
        ArchiveEntry {
            name: name.into(),
            size,
            compressed_size: None,
            is_directory: false,
        }
    }

    #[test]
    fn opens_nested_archives_and_returns_to_parent() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("note.txt");
        std::fs::write(&source, "hello").unwrap();
        let inner = temp.path().join("inner.zip");
        archive_core::create_zip(&inner, &[source], None).unwrap();
        let outer = temp.path().join("outer.zip");
        archive_core::create_zip(&outer, &[inner], None).unwrap();

        let mut app = ArchiveApp::default();
        app.open_archive_path(outer.clone());
        app.open_nested_archive(0);
        assert_eq!(app.nested_archives.len(), 1);
        assert_eq!(app.entries[0].name, "note.txt");
        let extracted = app.archive_path.clone().unwrap();
        assert!(extracted.exists());
        assert!(!app.can_update_archive());
        app.leave_nested_archive();
        assert_eq!(app.archive_path.as_ref(), Some(&outer));
        assert!(app.nested_archives.is_empty());
        assert!(!extracted.exists());
    }

    #[test]
    fn updates_view_when_search_sort_or_entries_change() {
        let mut app = ArchiveApp::default();
        app.set_entries(vec![entry("Beta", 2), entry("alpha", 1), entry("Gamma", 3)]);
        app.update_entry_view();
        assert_eq!(app.entry_view.as_ref().unwrap().indices, [1, 0, 2]);
        assert_eq!(app.total_size(), 6);

        app.search = "  ALP ".into();
        app.update_entry_view();
        assert_eq!(app.entry_view.as_ref().unwrap().indices, [1]);

        app.search.clear();
        app.sort_column = SortColumn::Size;
        app.sort_ascending = false;
        app.update_entry_view();
        assert_eq!(app.entry_view.as_ref().unwrap().indices, [2, 0, 1]);

        app.set_entries(vec![entry("Other", 9)]);
        app.update_entry_view();
        assert_eq!(app.entry_view.as_ref().unwrap().indices, [0]);
        assert_eq!(app.total_size(), 9);
    }
}
