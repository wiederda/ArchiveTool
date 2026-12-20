use std::collections::BTreeMap;
use std::path::PathBuf;

type Backup = BTreeMap<String, Option<String>>;

#[derive(Default)]
pub struct ExplorerSettings {
    pub open_with: bool,
    pub default_app: bool,
    pub backup: Backup,
}

impl ExplorerSettings {
    fn path() -> Result<PathBuf, String> {
        std::env::var_os("LOCALAPPDATA")
            .filter(|value| !value.is_empty())
            .map(|base| {
                PathBuf::from(base)
                    .join("ArchiveTool")
                    .join("explorer.json")
            })
            .ok_or_else(|| "LOCALAPPDATA ist nicht verfügbar.".into())
    }

    pub fn load() -> Result<Self, String> {
        let path = Self::path()?;
        let data = match std::fs::read(path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return Ok(Self::default());
            }
            Err(error) => {
                return Err(format!(
                    "Explorer-Einstellungen konnten nicht gelesen werden: {error}"
                ));
            }
        };
        let (open_with, default_app, backup) = serde_json::from_slice(&data)
            .map_err(|error| format!("Explorer-Einstellungen sind ungültig: {error}"))?;
        Ok(Self {
            open_with,
            default_app,
            backup,
        })
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::path()?;
        let parent = path
            .parent()
            .ok_or_else(|| "Ungültiger Einstellungspfad.".to_string())?;
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        let mut file =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        serde_json::to_writer(&mut file, &(self.open_with, self.default_app, &self.backup))
            .map_err(|error| error.to_string())?;
        file.persist(path).map_err(|error| error.to_string())?;
        Ok(())
    }
}
