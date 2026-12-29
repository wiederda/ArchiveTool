use std::path::PathBuf;

use anyhow::{Context, Result};
use archive_core::{
    ArchiveFormat, OperationReport, TarCompression, add_to_archive, create_7z, create_tar,
    create_zip, extract_all, extract_selection, list_entries_with_password,
    remove_entries_from_archive, rename_entry_in_archive, replace_entry_in_archive,
    test_archive_with_password,
};
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "archive-cli", version, about = "Modularer Archivmanager")]
struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    List {
        archive: PathBuf,
        /// Passwort für verschlüsselte ZIP- und 7z-Archive
        #[arg(long = "password", short = 'p')]
        password: Option<String>,
    },
    Extract {
        archive: PathBuf,
        /// Einzelne Einträge; ohne Angabe wird das gesamte Archiv entpackt.
        #[arg(long = "entry")]
        entries: Vec<String>,
        #[arg(long, default_value = ".")]
        output: PathBuf,
        /// Passwort für verschlüsselte ZIP- und 7z-Archive
        #[arg(long = "password", short = 'p')]
        password: Option<String>,
    },
    Create {
        archive: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// Passwort zum Verschlüsseln von ZIP- und 7z-Archiven
        #[arg(long = "password", short = 'p')]
        password: Option<String>,
    },
    Add {
        archive: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    AddEntries {
        archive: PathBuf,
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
    },
    Rename {
        archive: PathBuf,
        /// Vorhandener Eintrag oder Verzeichnis.
        entry: String,
        /// Neuer Name innerhalb des Archivs.
        name: String,
    },
    Replace {
        archive: PathBuf,
        /// Eintrag im Archiv, dessen Inhalt ersetzt wird.
        entry: String,
        /// Lokale Datei mit dem neuen Inhalt.
        file: PathBuf,
    },
    Delete {
        archive: PathBuf,
        #[arg(required = true)]
        entries: Vec<String>,
    },
    Test {
        archive: PathBuf,
        /// Passwort für verschlüsselte ZIP- und 7z-Archive
        #[arg(long = "password", short = 'p')]
        password: Option<String>,
    },
    Info {
        archive: PathBuf,
        /// Passwort für verschlüsselte ZIP- und 7z-Archive
        #[arg(long = "password", short = 'p')]
        password: Option<String>,
    },
}

fn main() -> Result<()> {
    let args = Args::parse();
    match args.command {
        Command::List { archive, password } => {
            for entry in list_entries_with_password(&archive, password.as_deref())? {
                let kind = if entry.is_directory { "<DIR>" } else { "     " };
                println!("{kind} {:>12}  {}", entry.size, entry.name);
            }
        }
        Command::Extract {
            archive,
            entries,
            output,
            password,
        } => {
            let report = if entries.is_empty() {
                extract_all(&archive, &output, password.as_deref())?
            } else {
                extract_selection(&archive, &entries, &output, password.as_deref())?
            };
            finish_report(report, "Extrahiert")?;
        }
        Command::Create {
            archive,
            inputs,
            password,
        } => {
            if let Some(compression) = TarCompression::from_path(&archive) {
                if password.is_some() {
                    anyhow::bail!("TAR-Archive unterstützen keine Passwortverschlüsselung");
                }
                create_tar(&archive, &inputs, compression)?;
            } else {
                match archive.extension().and_then(|extension| extension.to_str()) {
                    Some(extension) if extension.eq_ignore_ascii_case("7z") => {
                        create_7z(&archive, &inputs, password.as_deref())?
                    }
                    Some(extension) if extension.eq_ignore_ascii_case("zip") => {
                        create_zip(&archive, &inputs, password.as_deref())?
                    }
                    _ => anyhow::bail!("Zieldatei muss eine ZIP-, 7z- oder TAR-Endung haben"),
                }
            }
            println!("Erstellt: {}", archive.display());
        }
        Command::Add { archive, inputs } | Command::AddEntries { archive, inputs } => {
            let report = add_to_archive(&archive, &inputs)?;
            println!(
                "Aktualisiert: {added} hinzugefügt, {replaced} ersetzt",
                added = report.added,
                replaced = report.replaced
            );
        }
        Command::Rename {
            archive,
            entry,
            name,
        } => {
            let report = rename_entry_in_archive(&archive, &entry, &name)?;
            println!("Umbenannt: {} Einträge", report.renamed);
        }
        Command::Replace {
            archive,
            entry,
            file,
        } => {
            let report = replace_entry_in_archive(&archive, &entry, &file)?;
            println!("Ersetzt: {} Einträge", report.replaced);
        }
        Command::Delete { archive, entries } => {
            let report = remove_entries_from_archive(&archive, &entries)?;
            println!("Entfernt: {} Einträge", report.removed);
        }
        Command::Test { archive, password } => {
            let report = test_archive_with_password(&archive, password.as_deref())?;
            finish_report(report, "Geprüft")?;
        }
        Command::Info { archive, password } => {
            let format = ArchiveFormat::detect(&archive)?;
            let entries = list_entries_with_password(&archive, password.as_deref())?;
            let total: u64 = entries.iter().map(|entry| entry.size).sum();
            let compressed: u64 = entries
                .iter()
                .filter_map(|entry| entry.compressed_size)
                .sum();
            let has_compressed = entries.iter().any(|entry| entry.compressed_size.is_some());
            let bytes = std::fs::metadata(&archive)
                .with_context(|| format!("{} konnte nicht gelesen werden", archive.display()))?
                .len();
            println!("Archiv:       {}", archive.display());
            println!("Format:       {format}");
            println!("Dateigröße:   {bytes} B");
            println!("Einträge:     {}", entries.len());
            println!("Gesamtgröße:  {total} B");
            if has_compressed {
                println!("Komprimiert:  {compressed} B");
            } else {
                println!("Komprimiert:  –");
            }
        }
    }
    Ok(())
}

fn finish_report(report: OperationReport, verb: &str) -> Result<()> {
    if report.is_success() {
        println!("{verb}: {} Einträge", report.processed);
        return Ok(());
    }

    for failure in &report.failures {
        eprintln!("Fehler bei {}: {}", failure.name, failure.message);
    }
    anyhow::bail!(
        "{verb}: {} von {} Einträgen fehlgeschlagen",
        report.failures.len(),
        report.processed + report.failures.len()
    )
}
