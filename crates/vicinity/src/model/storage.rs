//! The file with the remembered devices.

use std::{
    fs, io,
    io::Write as _,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
};

use jiff::Timestamp;
use tempfile::NamedTempFile;
use vicinity_core::inventory::Inventory;

/// The folder below the home folder.
const FOLDER: &str = "Library/Application Support/Vicinity";
const FILE: &str = "devices.json";

/// Reads and writes the remembered devices.
#[derive(Clone, Debug, Default)]
pub struct Storage {
    /// `None` keeps the devices only in memory.
    path: Option<PathBuf>,
    /// The number of the latest written version. The writes run on several
    /// threads, and an older version must not replace a newer one.
    written: Arc<Mutex<u64>>,
}

/// The result of reading the file.
#[derive(Debug)]
pub struct Loaded {
    pub inventory: Inventory,
    /// What the user must know about a damaged file.
    pub warning: Option<String>,
}

impl Storage {
    /// Stores the devices in a file.
    pub fn at(path: PathBuf) -> Self {
        Self {
            path: Some(path),
            written: Arc::default(),
        }
    }

    /// Stores the devices in the home folder of the user.
    pub fn in_home() -> Self {
        match std::env::home_dir() {
            Some(home) => Self::at(home.join(FOLDER).join(FILE)),
            None => {
                log::error!("the devices are not saved, because there is no home folder");
                Self::default()
            }
        }
    }

    /// Reads the devices. A damaged file gets another name, so the next write
    /// does not destroy it.
    pub fn load(&mut self) -> Loaded {
        let empty = |warning| Loaded {
            inventory: Inventory::default(),
            warning,
        };
        let Some(path) = &self.path else {
            return empty(None);
        };
        let content = match fs::read(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return empty(None),
            content => content,
        };
        match content.and_then(|content| Ok(serde_json::from_slice(&content)?)) {
            Ok(inventory) => Loaded {
                inventory,
                warning: None,
            },
            Err(error) => {
                log::error!("the remembered devices are not readable: {error}");
                empty(Some(self.set_aside()))
            }
        }
    }

    /// Renames the file, and explains what happened. If the file cannot get
    /// another name, the app must not replace it.
    fn set_aside(&mut self) -> String {
        let name = format!("devices-damaged-{}.json", Timestamp::now().as_second());
        let result = self
            .path
            .as_ref()
            .map(|path| fs::rename(path, path.with_file_name(&name)));
        match result {
            Some(Err(error)) => {
                self.path = None;
                format!(
                    "The file with your devices is not readable ({error}). Vicinity does not save \
                     changes now. Check the permissions of ~/{FOLDER}, and start Vicinity again."
                )
            }
            _ => format!(
                "The file with your devices is damaged. Vicinity starts with an empty list, and \
                 keeps the file as {name} in ~/{FOLDER}."
            ),
        }
    }

    /// Writes the devices. The file is always complete, because the new file
    /// replaces the old one at once. The content reaches the disk before the
    /// replacement, so a power failure does not leave an empty file.
    ///
    /// `version` is a number that increases with each change.
    ///
    /// # Errors
    ///
    /// Returns an error if macOS does not write the file.
    pub fn save(&self, inventory: &Inventory, version: u64) -> io::Result<()> {
        let Some(path) = &self.path else {
            return Ok(());
        };
        let mut written = self.written.lock().unwrap_or_else(PoisonError::into_inner);
        if version <= *written {
            return Ok(());
        }
        let folder = path.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(folder)?;
        let mut file = NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut file, inventory)?;
        file.flush()?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        *written = version;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo;

    #[test]
    fn a_saved_inventory_returns() {
        let folder = tempfile::tempdir().unwrap();
        let mut storage = Storage::at(folder.path().join("Vicinity").join(FILE));
        assert_eq!(storage.load().inventory, Inventory::default());
        let inventory = demo::inventory();
        storage.save(&inventory, 2).unwrap();
        // An older version arrives late.
        storage.save(&Inventory::default(), 1).unwrap();
        let loaded = storage.load();
        assert_eq!(loaded.inventory, inventory);
        assert_eq!(loaded.warning, None);
    }

    #[test]
    fn a_damaged_file_is_not_lost() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        fs::write(&path, "{\"networks\":[").unwrap();
        let mut storage = Storage::at(path.clone());
        let loaded = storage.load();
        assert!(loaded.warning.unwrap().contains("damaged"));
        assert!(!path.exists());
        let kept: Vec<_> = fs::read_dir(folder.path()).unwrap().flatten().collect();
        assert_eq!(kept.len(), 1);
        assert_eq!(fs::read(kept[0].path()).unwrap(), b"{\"networks\":[");
    }
}
