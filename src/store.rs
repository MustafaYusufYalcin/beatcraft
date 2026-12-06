//! Where the GUI keeps saved projects and the autosave: files in the projects folder on native
//! builds, and window.localStorage in the browser build. Both backends expose the same functions.
//! Times are Unix milliseconds.

/// A saved project as the Open lists show it.
#[derive(Clone, Debug, PartialEq)]
pub struct Saved {
    /// The name shown in the list (the file name without `.beatcraft.json`, or the storage name).
    pub name: String,
    /// What `read` takes: a file path on native, a localStorage key on the web.
    pub key: String,
    pub saved_ms: u64,
}

/// The projects folder, ~/Music/BeatCraft. Only the native build writes files here; the WAV export
/// that uses it is hidden in the browser build.
pub fn projects_dir() -> std::path::PathBuf {
    let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into());
    std::path::PathBuf::from(home).join("Music").join("BeatCraft")
}

/// The newest explicit save, or None when nothing has been saved yet.
pub fn last_save_ms() -> Option<u64> {
    list().iter().map(|s| s.saved_ms).max()
}

#[cfg(not(target_arch = "wasm32"))]
mod backend {
    use super::{projects_dir, Saved};
    use std::time::UNIX_EPOCH;

    const PROJECT_EXT: &str = ".beatcraft.json";
    /// Not listed as a saved project: it does not end in `.beatcraft.json`.
    const AUTOSAVE_FILE: &str = "autosave.recovery.json";
    const PREFS_FILE: &str = "settings.json";

    fn modified_ms(path: &std::path::Path) -> Option<u64> {
        let modified = std::fs::metadata(path).ok()?.modified().ok()?;
        modified.duration_since(UNIX_EPOCH).ok().map(|d| d.as_millis() as u64)
    }

    /// The saved projects, sorted by path.
    pub fn list() -> Vec<Saved> {
        let mut v: Vec<Saved> = std::fs::read_dir(projects_dir())
            .map(|r| {
                r.filter_map(|e| e.ok().map(|e| e.path()))
                    .filter_map(|path| {
                        let name = path.file_name()?.to_string_lossy().strip_suffix(PROJECT_EXT)?.to_string();
                        let saved_ms = modified_ms(&path)?;
                        Some(Saved { name, key: path.to_string_lossy().into_owned(), saved_ms })
                    })
                    .collect()
            })
            .unwrap_or_default();
        v.sort_by(|a, b| a.key.cmp(&b.key));
        v
    }

    /// The project text stored under `key` (a path from `list`).
    pub fn read(key: &str) -> Option<String> {
        std::fs::read_to_string(key).ok()
    }

    /// Writes a saved project named `stem`. Returns where it went, for the hint line.
    pub fn write(stem: &str, json: &str) -> Result<String, String> {
        let dir = projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let file = dir.join(format!("{stem}{PROJECT_EXT}"));
        std::fs::write(&file, json).map_err(|e| e.to_string())?;
        Ok(file.display().to_string())
    }

    /// The autosave and its time, if there is one.
    pub fn autosave_read() -> Option<(u64, String)> {
        let path = projects_dir().join(AUTOSAVE_FILE);
        let saved_ms = modified_ms(&path)?;
        Some((saved_ms, std::fs::read_to_string(&path).ok()?))
    }

    /// Replaces the autosave. The text goes to a temporary file first, so a crash mid-write
    /// leaves the previous autosave in place.
    pub fn autosave_write(json: &str) -> Result<(), String> {
        let dir = projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("{AUTOSAVE_FILE}.tmp"));
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(AUTOSAVE_FILE)).map_err(|e| e.to_string())
    }

    /// Removes the autosave (the user chose Discard).
    pub fn autosave_discard() {
        let _ = std::fs::remove_file(projects_dir().join(AUTOSAVE_FILE));
    }

    /// The app preferences text, if any were saved. Not a project: the name does not end in
    /// `.beatcraft.json`, so it is never listed.
    pub fn prefs_read() -> Option<String> {
        std::fs::read_to_string(projects_dir().join(PREFS_FILE)).ok()
    }

    /// Replaces the app preferences, through a temporary file like the autosave.
    pub fn prefs_write(json: &str) -> Result<(), String> {
        let dir = projects_dir();
        let _ = std::fs::create_dir_all(&dir);
        let tmp = dir.join(format!("{PREFS_FILE}.tmp"));
        std::fs::write(&tmp, json).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, dir.join(PREFS_FILE)).map_err(|e| e.to_string())
    }
}

#[cfg(target_arch = "wasm32")]
mod backend {
    use super::Saved;
    use web_time::{SystemTime, UNIX_EPOCH};

    /// The project JSON, one key per saved project.
    const PROJECT_PREFIX: &str = "beatcraft:project:";
    /// The save time of each project, in its own small key so listing never parses project JSON.
    const STAMP_PREFIX: &str = "beatcraft:saved-at:";
    const AUTOSAVE_KEY: &str = "beatcraft:autosave";
    const AUTOSAVE_AT_KEY: &str = "beatcraft:autosave-at";
    const PREFS_KEY: &str = "beatcraft:settings";

    fn storage() -> Option<web_sys::Storage> {
        web_sys::window()?.local_storage().ok().flatten()
    }

    fn get(key: &str) -> Option<String> {
        storage()?.get_item(key).ok().flatten()
    }

    fn stamp_of(key: &str) -> Option<u64> {
        get(key)?.parse().ok()
    }

    fn now_ms() -> u64 {
        SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
    }

    /// Stores `json` and its time under `key` and `stamp_key`. The stamp is written last, so a
    /// failed write never shows as newer than the save it replaced.
    fn put(key: &str, stamp_key: &str, json: &str) -> Result<(), String> {
        let s = storage().ok_or("browser storage is not available")?;
        s.set_item(key, json).map_err(|_| "browser storage is full".to_string())?;
        s.set_item(stamp_key, &now_ms().to_string()).map_err(|_| "browser storage is full".to_string())
    }

    /// The saved projects, sorted by name.
    pub fn list() -> Vec<Saved> {
        let Some(s) = storage() else { return Vec::new() };
        let n = s.length().unwrap_or(0);
        let mut v: Vec<Saved> = (0..n)
            .filter_map(|i| s.key(i).ok().flatten())
            .filter_map(|key| {
                let name = key.strip_prefix(PROJECT_PREFIX)?.to_string();
                let saved_ms = stamp_of(&format!("{STAMP_PREFIX}{name}")).unwrap_or(0);
                Some(Saved { name, key, saved_ms })
            })
            .collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// The project JSON stored under `key` (a key from `list`).
    pub fn read(key: &str) -> Option<String> {
        get(key)
    }

    /// Saves a project named `stem` in this browser. Returns a description for the hint line.
    pub fn write(stem: &str, json: &str) -> Result<String, String> {
        put(&format!("{PROJECT_PREFIX}{stem}"), &format!("{STAMP_PREFIX}{stem}"), json)?;
        Ok(format!("browser storage as {stem}"))
    }

    /// The autosave and its time, if there is one.
    pub fn autosave_read() -> Option<(u64, String)> {
        Some((stamp_of(AUTOSAVE_AT_KEY)?, get(AUTOSAVE_KEY)?))
    }

    pub fn autosave_write(json: &str) -> Result<(), String> {
        put(AUTOSAVE_KEY, AUTOSAVE_AT_KEY, json)
    }

    pub fn prefs_read() -> Option<String> {
        get(PREFS_KEY)
    }

    pub fn prefs_write(json: &str) -> Result<(), String> {
        storage().ok_or("browser storage is not available")?.set_item(PREFS_KEY, json).map_err(|_| "browser storage is full".to_string())
    }

    pub fn autosave_discard() {
        if let Some(s) = storage() {
            let _ = s.remove_item(AUTOSAVE_KEY);
            let _ = s.remove_item(AUTOSAVE_AT_KEY);
        }
    }
}

pub use backend::*;
