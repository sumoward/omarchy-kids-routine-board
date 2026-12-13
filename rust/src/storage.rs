use crate::models::{AppState, new_id};
use std::ffi::OsStr;
use std::fs::{self, DirBuilder, File, OpenOptions};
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

fn is_dedicated_app_dir(dir: &Path) -> bool {
    dir.file_name() == Some(OsStr::new(STATE_DIR_NAME))
}

fn create_private_dir_if_missing(dir: &Path) -> Result<(), StorageError> {
    if dir.as_os_str().is_empty() || dir.exists() {
        return Ok(());
    }
    let mut builder = DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(|source| StorageError::Io {
        path: dir.to_path_buf(),
        source,
    })
}

#[cfg(unix)]
const fn o_nofollow_flag() -> i32 {
    #[cfg(all(target_os = "linux", any(target_arch = "aarch64", target_arch = "arm")))]
    {
        0o100000
    }
    #[cfg(all(
        target_os = "linux",
        not(any(target_arch = "aarch64", target_arch = "arm"))
    ))]
    {
        0o400000
    }
    #[cfg(any(
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    ))]
    {
        0x0100
    }
    #[cfg(not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd"
    )))]
    {
        0
    }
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

    // Create missing parent with 0700, but never alter permissions on an existing
    // caller-owned directory during lock acquisition.
    create_private_dir_if_missing(parent)?;

    let lock_path = lock_path_for(path);
    let mut opts = OpenOptions::new();
    opts.read(true).write(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
        opts.custom_flags(o_nofollow_flag());
    }
    let file = opts.open(&lock_path).map_err(|source| StorageError::Io {
        path: lock_path.clone(),
        source,
    })?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if file.metadata().is_ok_and(|meta| meta.is_file()) {
            let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        }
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

    create_private_dir_if_missing(parent)?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if is_dedicated_app_dir(parent) {
            let _ = fs::set_permissions(parent, fs::Permissions::from_mode(0o700));
        }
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

    #[cfg(unix)]
    #[test]
    fn opening_existing_state_preserves_custom_parent_directory_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let custom_dir = tmp.path().join("shared-dir");
        fs::create_dir(&custom_dir).unwrap();
        fs::set_permissions(&custom_dir, fs::Permissions::from_mode(0o750)).unwrap();

        let path = custom_dir.join(STATE_FILE_NAME);
        let state = AppState::default_starter();
        let payload = serde_json::to_vec_pretty(&state).unwrap();
        fs::write(&path, payload).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();

        let loaded = load_or_init_locked(&path).unwrap();
        assert_eq!(loaded, state);
        assert_eq!(
            fs::metadata(&custom_dir).unwrap().permissions().mode() & 0o777,
            0o750
        );

        let lock_before = lock_path_for(&path);
        fs::set_permissions(&custom_dir, fs::Permissions::from_mode(0o770)).unwrap();
        save_atomic(&path, &state).unwrap();
        let lock_after = lock_path_for(&path);
        assert_eq!(lock_before, lock_after);
        assert_eq!(
            fs::metadata(&custom_dir).unwrap().permissions().mode() & 0o777,
            0o770
        );
    }

    #[cfg(unix)]
    #[test]
    fn refuses_symlink_lock_path_without_changing_target_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let target = tmp.path().join("unrelated.txt");
        fs::write(&target, "hello").unwrap();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o644)).unwrap();

        let state_path = tmp.path().join(STATE_FILE_NAME);
        let lock_path = lock_path_for(&state_path);
        std::os::unix::fs::symlink(&target, &lock_path).unwrap();

        assert!(acquire_state_lock(&state_path).is_err());
        assert_eq!(
            fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o644
        );
    }

    #[cfg(unix)]
    #[test]
    fn load_existing_works_in_read_only_directory_without_lock_file() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = TempDir::new().unwrap();
        let dir = tmp.path().join("ro-state");
        fs::create_dir(&dir).unwrap();
        let state_path = dir.join(STATE_FILE_NAME);
        let state = AppState::default_starter();
        save_atomic(&state_path, &state).unwrap();

        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let loaded = load_existing(&state_path).unwrap().unwrap();
        assert_eq!(loaded, state);

        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    }
}
