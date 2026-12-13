use crate::models::{AppState, new_id};
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const STATE_DIR_ENV: &str = "OMARCHY_KIDS_STATE_DIR";
pub const STATE_DIR_NAME: &str = "omarchy-kids-routines";
pub const STATE_FILE_NAME: &str = "state.json";

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("Could not determine local state directory")]
    NoStateDir,
    #[error("I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("State file is invalid JSON at {path}: {source}")]
    CorruptJson {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("Failed to serialize state: {0}")]
    Serialize(#[from] serde_json::Error),
}

pub fn default_state_path() -> Result<PathBuf, StorageError> {
    if let Ok(override_dir) = std::env::var(STATE_DIR_ENV) {
        let trimmed = override_dir.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed).join(STATE_FILE_NAME));
        }
    }

    let base = dirs::state_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join(".local").join("state")))
        .ok_or(StorageError::NoStateDir)?;

    Ok(base.join(STATE_DIR_NAME).join(STATE_FILE_NAME))
}

pub fn lock_path_for(path: &Path) -> PathBuf {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(STATE_FILE_NAME);
    parent.join(format!(".{file_name}.lock"))
}

pub fn acquire_state_lock(path: &Path) -> Result<File, StorageError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(parent).map_err(|source| StorageError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if parent != std::env::temp_dir() {
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
    }

    let lock_path = lock_path_for(path);
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let file = opts.open(&lock_path).map_err(|source| StorageError::Io {
        path: lock_path.clone(),
        source,
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&lock_path, fs::Permissions::from_mode(0o600));
    }
    file.lock().map_err(|source| StorageError::Io {
        path: lock_path,
        source,
    })?;
    Ok(file)
}

pub fn load_existing(path: &Path) -> Result<Option<AppState>, StorageError> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = fs::read_to_string(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    serde_json::from_str(&raw)
        .map(Some)
        .map_err(|source| StorageError::CorruptJson {
            path: path.to_path_buf(),
            source,
        })
}

pub fn load_or_init_locked(path: &Path) -> Result<AppState, StorageError> {
    let _lock = acquire_state_lock(path)?;
    load_or_init(path)
}

pub fn load_or_init(path: &Path) -> Result<AppState, StorageError> {
    if !path.exists() {
        let state = AppState::default_starter();
        save_atomic(path, &state)?;
        return Ok(state);
    }

    let raw = fs::read_to_string(path).map_err(|source| StorageError::Io {
        path: path.to_path_buf(),
        source,
    })?;

    serde_json::from_str(&raw).map_err(|source| StorageError::CorruptJson {
        path: path.to_path_buf(),
        source,
    })
}

pub fn save_atomic(path: &Path, state: &AppState) -> Result<(), StorageError> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));

    fs::create_dir_all(parent).map_err(|source| StorageError::Io {
        path: parent.to_path_buf(),
        source,
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
    }

    let payload = serde_json::to_vec_pretty(state)?;
    let tmp_name = format!(".{STATE_FILE_NAME}.tmp.{}.{}", std::process::id(), new_id());
    let tmp_path = parent.join(tmp_name);

    let write_res = (|| -> Result<(), std::io::Error> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp_path)?;
        file.write_all(&payload)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        Ok(())
    })();

    if let Err(source) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(StorageError::Io {
            path: tmp_path,
            source,
        });
    }

    fs::rename(&tmp_path, path).map_err(|source| {
        let _ = fs::remove_file(&tmp_path);
        StorageError::Io {
            path: path.to_path_buf(),
            source,
        }
    })?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn load_or_init_creates_starter_state_and_reloads_cleanly() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join("nested").join(STATE_FILE_NAME);

        let initial = load_or_init(&path).unwrap();
        assert_eq!(initial.children.len(), 1);
        assert!(path.exists());

        let reloaded = load_or_init(&path).unwrap();
        assert_eq!(initial, reloaded);
    }

    #[test]
    fn atomic_save_leaves_no_temp_files_and_sets_private_permissions() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        let mut state = AppState::default_starter();
        state.children[0].name = "Maya".to_string();

        save_atomic(&path, &state).unwrap();

        let entries: Vec<_> = fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert_eq!(entries, vec![STATE_FILE_NAME.to_string()]);

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn corrupt_state_file_returns_error_instead_of_overwriting() {
        let tmp = TempDir::new().unwrap();
        let path = tmp.path().join(STATE_FILE_NAME);
        fs::write(&path, "{not-valid-json").unwrap();

        let err = load_or_init(&path).unwrap_err();
        assert!(matches!(err, StorageError::CorruptJson { .. }));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{not-valid-json");
    }
}
