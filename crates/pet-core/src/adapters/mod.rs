pub mod codex;
pub mod dsh;
pub mod orca;

use std::fs;
use std::path::Path;
use std::time::SystemTime;

/// Lightweight `(mtime, size)` signature for zero-scan stat-gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FileStamp {
    pub modified: Option<SystemTime>,
    pub size: u64,
}

impl FileStamp {
    pub fn read(path: &Path) -> Self {
        match fs::metadata(path) {
            Ok(meta) => Self {
                modified: meta.modified().ok(),
                size: meta.len(),
            },
            Err(_) => Self {
                modified: None,
                size: 0,
            },
        }
    }
}

/// Combined stamp of a SQLite database and its WAL/SHM sidecars.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SqliteStamp {
    pub db: FileStamp,
    pub wal: FileStamp,
    pub shm: FileStamp,
}

impl SqliteStamp {
    pub fn read(db_path: &Path) -> Self {
        let s = db_path.to_string_lossy();
        let wal_path = format!("{s}-wal");
        let shm_path = format!("{s}-shm");
        Self {
            db: FileStamp::read(db_path),
            wal: FileStamp::read(Path::new(&wal_path)),
            shm: FileStamp::read(Path::new(&shm_path)),
        }
    }

    pub fn exists(&self) -> bool {
        self.db.modified.is_some()
    }
}

pub fn file_uri_readonly(path: &Path) -> String {
    let normalized = path.to_string_lossy().replace('\\', "/");
    let has_wal = Path::new(&format!("{}-wal", path.to_string_lossy())).exists();
    let prefix = if normalized.starts_with('/') {
        "file://"
    } else {
        "file:///"
    };
    let encoded = normalized.replace(' ', "%20").replace('#', "%23");
    if has_wal {
        format!("{prefix}{encoded}?mode=ro")
    } else {
        format!("{prefix}{encoded}?mode=ro&immutable=1")
    }
}
