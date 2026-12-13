//! Read a closed WebView database, including commits still in its WAL.
//! Never create a disk copy of the old database, WAL or protected tables.
use super::*;
use rusqlite::{OpenFlags, config::DbConfig};

const JOURNAL: StorageError = StorageError::LegacyJournal;

// The connection must be dropped before either Windows deny-write handle.
// SQLite locking on its own would allow writers to change the source during
// the projection, or create/update a shared-memory index in the old folder.
pub(super) struct Snapshot {
    pub(super) source: DataStore,
    _database: fs::File,
    _wal: Option<fs::File>,
}

fn sidecar(legacy: &Path, suffix: &str) -> Result<Option<fs::File>, StorageError> {
    let path = legacy.join(format!("{DB}{suffix}"));
    match fs::symlink_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(m) if !m.is_file() || !plain(&m) => Err(JOURNAL),
        Ok(m) if m.len() == 0 => Ok(None),
        Ok(_) => read_only(&path).map(Some),
    }
}

// SQLite can treat an invalid WAL header as an empty log. Fail visibly
// instead of permanently importing stale main-file settings in that case.
// Frame checksums, commit boundaries and an interrupted tail are SQLite's job.
fn check_header(mut db: &fs::File, mut wal: &fs::File) -> Result<(), StorageError> {
    let mut main = [0u8; 20];
    let mut header = [0u8; 32];
    db.read_exact(&mut main).map_err(|_| JOURNAL)?;
    wal.read_exact(&mut header).map_err(|_| JOURNAL)?;
    let word = |i| u32::from_be_bytes(header[i..i + 4].try_into().unwrap());
    let magic = word(0);
    let size = word(8);
    let db_size = u16::from_be_bytes([main[16], main[17]]);
    if &main[..16] != b"SQLite format 3\0"
        || main[18..20] != [2, 2]
        || magic & !1 != 0x377f_0682
        || word(4) != 3_007_000
        || !(512..=65536).contains(&size)
        || !size.is_power_of_two()
        || size != if db_size == 1 { 65536 } else { db_size as u32 }
        || wal.metadata()?.len() < 32 + 24 + u64::from(size)
    {
        return Err(JOURNAL);
    }
    // WAL words are stored big-endian. The low bit of the magic selects
    // how each pair of input words is interpreted for the rolling checksum.
    let input = |i| {
        if magic & 1 == 0 {
            word(i).swap_bytes()
        } else {
            word(i)
        }
    };
    let (mut a, mut b) = (0u32, 0u32);
    for i in [0, 8, 16] {
        a = a.wrapping_add(input(i)).wrapping_add(b);
        b = b.wrapping_add(input(i + 4)).wrapping_add(a);
    }
    if (a, b) != (word(24), word(28)) {
        return Err(JOURNAL);
    }
    Ok(())
}

impl Snapshot {
    pub(super) fn open(legacy: &Path) -> Result<Self, StorageError> {
        let path = legacy.join(DB);
        let database = read_only(&path)?;
        if sidecar(legacy, "-journal")?.is_some() {
            return Err(JOURNAL);
        }
        let wal = sidecar(legacy, "-wal")?;
        let mut uri = reqwest::Url::from_file_path(&path).map_err(|_| BAD)?;
        if uri.host_str().is_some() {
            return Err(BAD);
        }
        if let Some(log) = &wal {
            // Only Windows read_only() supplies FILE_SHARE_READ for both
            // files. It denies existing/new writers and replacement. Never
            // select the no-lock VFS without those external locks.
            if !cfg!(windows) {
                return Err(JOURNAL);
            }
            check_header(&database, log)?;
            uri.set_query(Some("mode=ro&vfs=win32-none"));
        } else {
            uri.set_query(Some("mode=ro&immutable=1"));
        }
        let conn = Connection::open_with_flags(
            uri.as_str(),
            OpenFlags::SQLITE_OPEN_READ_ONLY
                | OpenFlags::SQLITE_OPEN_URI
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        if wal.is_some() {
            // Before the first read, force the index onto the SQLite heap.
            // A read-only WAL connection must not depend on a stale -shm,
            // create a missing one or checkpoint the source when it closes.
            let disabled = conn.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
            let mode: String = conn.query_row("PRAGMA locking_mode=EXCLUSIVE", [], |r| r.get(0))?;
            if !disabled || mode != "exclusive" {
                return Err(JOURNAL);
            }
        }
        conn.execute_batch(
            "PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY;",
        )?;
        let version = schema_version(&conn)?;
        if version != CURRENT_SCHEMA {
            return Err(StorageError::UnsupportedSchema(version));
        }
        Ok(Self {
            source: DataStore {
                data_dir: legacy.to_owned(),
                conn,
                upgrade_backup: None,
            },
            _database: database,
            _wal: wal,
        })
    }
}
