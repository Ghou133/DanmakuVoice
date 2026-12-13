//! Only the ordinary, argument-free portable entry asks for this projection.
//! The native profile lease has already been acquired. Explicit profile
//! paths and temporary test launches never discover a second profile.
use super::{OWNER, Profile};
use crate::embedded_ffmpeg::{plain_directory, plain_file};
use danmakuvoice_engine::storage::{DataStore, StorageError};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

const DATABASE: &str = "danmakuvoice.sqlite3";
const READ: &str = "无法打开旧版档案 [DV-N01]";
const WRITE: &str = "无法保存迁移后的档案 [DV-N02]";
#[cfg(any(windows, test))]
const CHOICE: &str = "请选择旧版档案 [DV-N03]";

// Only a recognized category may cross the first-run boundary. A raw
// SQLite, file or deserialization error can include private user data.
fn describe(error: StorageError) -> &'static str {
    match error {
        #[cfg(windows)]
        StorageError::Io(ref e) if matches!(e.raw_os_error(), Some(32 | 33)) => {
            "旧版档案正被占用 [DV-N04]"
        }
        StorageError::Io(_) => READ,
        StorageError::UnsupportedSchema(_) => "旧版档案版本不兼容 [DV-N06]",
        StorageError::LegacyDestination => WRITE,
        StorageError::LegacyJournal => "旧版日志无法读取 [DV-N05]",
        StorageError::LegacySound | StorageError::AssetMissing(_) => "旧版音效不完整 [DV-N07]",
        StorageError::CredentialsInUrl => "旧版服务地址含有额外信息 [DV-N09]",
        _ => "旧版设置未通过校验 [DV-N08]",
    }
}

// Pinned to the existing Store identity in docs/STORE-PUBLISHING.md.
// Do not enumerate installed applications or unrelated container directories.
#[cfg(any(windows, test))]
pub(crate) const FAMILY: &str = "CurePirsm.334999D231AD4_srm51y1gxbpqm";

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub enum LegacySettings {
    #[default]
    Auto,
    Desktop,
    Store,
}

pub(crate) fn legacy_home(origin: LegacySettings) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        let Some(root) = std::env::var_os("LOCALAPPDATA") else {
            return Ok(None);
        };
        let local = PathBuf::from(root);
        if !local.is_absolute()
            || !matches!(local.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
        {
            return Ok(None);
        }
        select_source(&local, origin)
    }
    #[cfg(not(windows))]
    {
        let _ = origin;
        Ok(None)
    }
}

#[cfg(any(windows, test))]
fn select_source(local: &Path, origin: LegacySettings) -> Result<Option<PathBuf>, String> {
    let locate = |segments: &[&str]| -> Result<Option<PathBuf>, String> {
        let mut path = local.to_owned();
        for part in segments {
            path.push(part);
            if !exists(&path, true).map_err(|_| READ)? {
                return Ok(None);
            }
        }
        Ok(exists(&path.join(DATABASE), false)
            .map_err(|_| READ)?
            .then_some(path))
    };
    let desktop = || locate(&["DanmakuVoice"]);
    let store = || locate(&["Packages", FAMILY, "LocalCache", "Local", "DanmakuVoice"]);
    let chosen = match origin {
        LegacySettings::Auto => match (desktop(), store()) {
            // A bad path for one edition must not hide the other edition.
            // Do not silently choose either one on the user's behalf.
            (Ok(None), other) | (other, Ok(None)) => other?,
            (Ok(Some(_)), _) | (_, Ok(Some(_))) => return Err(CHOICE.into()),
            (Err(e), Err(_)) => return Err(e),
        },
        LegacySettings::Desktop => desktop()?,
        LegacySettings::Store => store()?,
    };
    if origin != LegacySettings::Auto && chosen.is_none() {
        return Err(READ.into());
    }
    Ok(chosen)
}

fn exists(path: &Path, directory: bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta)
            if if directory {
                plain_directory(&meta)
            } else {
                plain_file(&meta)
            } =>
        {
            Ok(true)
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        _ => Err(io::Error::other("unexpected profile entry")),
    }
}

fn publish(from: &Path, to: &Path) -> io::Result<()> {
    tempfile::TempPath::try_from_path(from)?
        .persist_noclobber(to)
        .map_err(|e| e.error)
}

impl Profile {
    pub(crate) fn migrate_if_new(
        &self,
        discover: impl FnOnce() -> Result<Option<PathBuf>, String>,
    ) -> Result<bool, String> {
        let Self::Saved { path, .. } = self else {
            return Ok(false);
        };
        // An old native database, even one cleared from Settings, is authoritative.
        // A partially populated directory is not a new profile either.
        for entry in fs::read_dir(path).map_err(|_| WRITE)? {
            if entry.map_err(|_| WRITE)?.file_name() != OWNER {
                return Ok(false);
            }
        }
        let Some(legacy) = discover()? else {
            return Ok(false);
        };
        if !exists(&legacy, true).map_err(|_| READ)?
            || !exists(&legacy.join(DATABASE), false).map_err(|_| READ)?
        {
            // Discovery saw the file. Never commit a permanent blank profile
            // if the selected source disappeared before we could open it.
            return Err(READ.into());
        }
        let parent = path.parent().ok_or(WRITE)?;
        let tmp = tempfile::Builder::new()
            .prefix(".danmaku-new-")
            .tempdir_in(parent)
            .map_err(|_| WRITE)?;
        DataStore::stage_portable_settings(&legacy, tmp.path()).map_err(describe)?;
        let assets = tmp.path().join("assets");
        let output = path.join("assets");
        let sounds = fs::read_dir(&assets).map_err(|_| WRITE)?.next().is_some();
        if sounds {
            // Same volume. The snapshot contains only validated, registered
            // sounds. Do not combine it with another directory.
            if exists(&output, true).map_err(|_| WRITE)? {
                return Err(WRITE.into());
            }
            fs::rename(&assets, &output).map_err(|_| WRITE)?;
        }
        // Publish the self-contained database last, with no replacement.
        // Staging failures cannot leave an initialized blank database.
        if publish(&tmp.path().join(DATABASE), &path.join(DATABASE)).is_err() {
            if sounds {
                let _ = fs::rename(&output, &assets);
            }
            return Err(WRITE.into());
        }
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{OfflinePreview, PreviewAction};
    use danmakuvoice_engine::storage::DesktopPreferences;

    #[tokio::test]
    async fn migrate_once_under_the_native_writer_and_never_after_clear() {
        let tmp = tempfile::tempdir().unwrap();
        let legacy = tmp.path().join("DanmakuVoice");
        let mut old = DataStore::open(&legacy).unwrap();
        old.save_desktop_preferences(&DesktopPreferences {
            onboarding_done: true,
            master_volume: 0.25,
            ..Default::default()
        })
        .unwrap();
        let wav = tmp.path().join("bell.wav");
        fs::write(&wav, b"isolated asset").unwrap();
        let asset = old.import_asset(&wav, "bell").unwrap();
        drop(old);
        let original = fs::read(legacy.join(DATABASE)).unwrap();
        let (first, imported) =
            OfflinePreview::open_portable_from(tmp.path(), || Ok(Some(legacy.clone()))).unwrap();
        assert!(imported);
        assert_eq!(
            first.snapshot_since(None).unwrap()["preferences"]["master_volume"],
            0.25
        );
        assert!(
            OfflinePreview::open_portable_from(tmp.path(), || panic!(
                "source checked during conflict"
            ))
            .is_err()
        );
        first.apply(PreviewAction::VolumePercent(75)).await.unwrap();
        drop(first);
        let path = tmp.path().join(super::super::DIRECTORY);
        assert_eq!(
            fs::read(path.join(asset.relative_path)).unwrap(),
            b"isolated asset"
        );
        let open = || {
            OfflinePreview::open_portable_from(tmp.path(), || panic!("did not expect rediscovery"))
                .unwrap()
        };
        let (next, imported) = open();
        assert!(!imported);
        assert_eq!(
            next.snapshot_since(None).unwrap()["preferences"]["master_volume"],
            0.75
        );
        drop(next);
        DataStore::open(&path)
            .unwrap()
            .clear_application_data()
            .unwrap();
        let (empty, imported) = open();
        assert!(!imported);
        assert_eq!(
            empty.snapshot_since(None).unwrap()["preferences"]["master_volume"],
            1.
        );
        assert_eq!(fs::read(legacy.join(DATABASE)).unwrap(), original);
    }

    #[test]
    fn corrupt_previous_file_keeps_destination_retryable_and_skip_is_permanent() {
        let home = tempfile::tempdir().unwrap();
        let legacy = tempfile::tempdir().unwrap();
        fs::write(legacy.path().join(DATABASE), b"broken fixture").unwrap();
        let load =
            || OfflinePreview::open_portable_from(home.path(), || Ok(Some(legacy.path().into())));
        let err = load().err().unwrap();
        assert!(err.ends_with("[DV-N08]") && !err.contains("broken fixture"));
        assert!(
            !home
                .path()
                .join(super::super::DIRECTORY)
                .join(DATABASE)
                .exists()
        );
        assert!(load().is_err());
        drop(OfflinePreview::open_account_profile(Some(home.path())).unwrap());
        let (_, migrated) = load().unwrap();
        assert!(!migrated);
        assert_eq!(
            fs::read(legacy.path().join(DATABASE)).unwrap(),
            b"broken fixture"
        );
    }

    #[test]
    fn only_this_store_identity_is_eligible_and_two_databases_need_a_choice() {
        use LegacySettings::*;
        let root = tempfile::tempdir().unwrap();
        let path = root.path();
        let install = |base: &Path| {
            let home = base.join("DanmakuVoice");
            fs::create_dir_all(&home).unwrap();
            fs::write(home.join(DATABASE), b"probe never opens a database").unwrap();
            home
        };
        let packages = path.join("Packages");
        install(&packages.join("unrelated/LocalCache/Local"));
        let find = |origin| select_source(path, origin);
        assert_eq!(find(Auto).unwrap(), None);
        let store = install(&packages.join(FAMILY).join("LocalCache/Local"));
        assert_eq!(find(Auto).unwrap().as_ref(), Some(&store));
        assert!(find(Desktop).unwrap_err().ends_with("[DV-N01]"));
        let direct = install(path);
        assert!(find(Auto).unwrap_err().ends_with("[DV-N03]"));
        assert_eq!(find(Store).unwrap(), Some(store));
        assert_eq!(find(Desktop).unwrap(), Some(direct));
    }

    #[test]
    fn unavailable_edition_does_not_block_the_other_or_trick_auto_into_starting_fresh() {
        use LegacySettings::*;
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path();
        let direct = local.join("DanmakuVoice");
        let store = local
            .join("Packages")
            .join(FAMILY)
            .join("LocalCache/Local/DanmakuVoice");
        fs::create_dir_all(&store).unwrap();
        // A directory where the Store database should be is not a valid source.
        fs::create_dir(store.join(DATABASE)).unwrap();
        assert_eq!(select_source(local, Auto).unwrap_err(), READ);
        drop(DataStore::open(&direct).unwrap());
        assert_eq!(select_source(local, Auto).unwrap_err(), CHOICE);
        assert_eq!(select_source(local, Store).unwrap_err(), READ);
        assert_eq!(select_source(local, Desktop).unwrap().unwrap(), direct);
        let (_, changed) =
            OfflinePreview::open_portable_from(dir.path(), || select_source(local, Desktop))
                .unwrap();
        assert!(changed);
    }

    #[test]
    fn vanished_selection_stays_retryable_without_creating_a_blank_profile() {
        let dir = tempfile::tempdir().unwrap();
        let old = dir.path().join("DanmakuVoice");
        let open = || OfflinePreview::open_portable_from(dir.path(), || Ok(Some(old.clone())));
        assert_eq!(open().err().unwrap(), READ);
        assert!(!old.exists());
        assert!(
            !dir.path()
                .join(super::super::DIRECTORY)
                .join(DATABASE)
                .exists()
        );
        drop(DataStore::open(&old).unwrap());
        assert!(open().unwrap().1);
    }

    #[cfg(windows)]
    #[test]
    fn only_a_real_sharing_conflict_asks_for_the_old_writer_to_exit() {
        let dir = tempfile::tempdir().unwrap();
        let legacy = dir.path().join("DanmakuVoice");
        let writer = DataStore::open(&legacy).unwrap();
        let open = || OfflinePreview::open_portable_from(dir.path(), || Ok(Some(legacy.clone())));
        assert!(open().err().unwrap().ends_with("[DV-N04]"));
        drop(writer);
        fs::write(legacy.join(format!("{DATABASE}-wal")), b"broken journal").unwrap();
        assert!(open().err().unwrap().ends_with("[DV-N05]"));
        fs::remove_file(legacy.join(format!("{DATABASE}-wal"))).unwrap();
        assert!(open().unwrap().1);
    }

    #[test]
    fn missing_previous_profile_does_not_create_any_legacy_files() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("not-installed");
        let (_, migrated) = OfflinePreview::open_portable_from(dir.path(), || {
            select_source(&missing, LegacySettings::Auto)
        })
        .unwrap();
        assert!(!migrated && !missing.exists());
    }
}
