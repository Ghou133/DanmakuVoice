//! Seed *new* native profiles from the last WebView release. Never open
//! the original through DataStore::open: that runs upgrades, creates WAL
//! files and maintains backups. Only a schema-checked projection is staged.
use super::*;
mod snapshot;

const DB: &str = "danmakuvoice.sqlite3";
const BAD: StorageError = StorageError::InvalidConfigurationBackup;

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}

fn directory(path: &Path) -> Result<(), StorageError> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_dir() || !plain(&meta) {
        return Err(BAD);
    }
    Ok(())
}

fn read_only(path: &Path) -> Result<fs::File, StorageError> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || !plain(&meta) {
        return Err(BAD);
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
        };
        // Deny writers and replacement until the projection is complete.
        options
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path)?;
    let actual = file.metadata()?;
    if !actual.is_file() || !plain(&actual) {
        return Err(BAD);
    }
    Ok(file)
}

impl DataStore {
    /// Both directories must be explicit. The caller owns the new empty staging
    /// directory and publishes its database only after successful completion.
    pub fn stage_portable_settings(legacy: &Path, staging: &Path) -> Result<(), StorageError> {
        if !legacy.is_absolute() || !staging.is_absolute() {
            return Err(BAD);
        }
        directory(legacy)?;
        directory(staging)?;
        if fs::read_dir(staging)?.next().is_some() {
            return Err(BAD);
        }
        let snapshot = snapshot::Snapshot::open(legacy)?;
        let source = &snapshot.source;
        // No credential columns, secret/session tables, backups, browser
        // state, machine identifiers or live history enter the export.
        let connections = source.read_connections(
            "SELECT id,name,provider,settings_json,0 FROM connections ORDER BY name,id",
        )?;
        let config = source.configuration(connections)?;
        let prefs:DesktopPreferences=source.portable_row(
            "SELECT json_remove(json,'$.authenticated','$.broadcaster_uid') FROM settings WHERE key='desktop'")?;
        let overlay: OverlaySettings = source.portable_row(
            "SELECT json_remove(json,'$.token','$.enabled') FROM settings WHERE key='overlay'",
        )?;
        let obs = source.load_obs_settings()?;
        let mut target = Self::open(staging).map_err(|_| StorageError::LegacyDestination)?;
        // The only database file to be published is the closed main file.
        target
            .conn
            .pragma_update(None, "journal_mode", "DELETE")
            .map_err(|_| StorageError::LegacyDestination)?;
        target.with_savepoint(|target| {
            source.copy_managed_sounds(target).map_err(|e| match e {
                StorageError::LegacyDestination => e,
                _ => StorageError::LegacySound,
            })?;
            target.import_configuration(&config)?;
            for connection in &config.connections {
                for reference in source.reference_profiles(&connection.id)? {
                    if reference.connection_id != connection.id {
                        return Err(BAD);
                    }
                    // Keep the reference as metadata. Do not open external
                    // recordings. Playback revalidates them at point of use.
                    target.store_reference(&reference, false)?;
                }
            }
            target.save_desktop_preferences(&DesktopPreferences {
                authenticated: false,
                broadcaster_uid: None,
                native_welcome_dismissed: prefs.onboarding_done || prefs.native_welcome_dismissed,
                ..prefs
            })?;
            target.save_overlay_settings(&OverlaySettings {
                enabled: false,
                token: String::new(),
                ..overlay
            })?;
            // Carry the endpoint, never a password, a launch command, or
            // permission to control an OBS session on a different machine.
            target.save_obs_settings(&ObsSettings {
                enabled: false,
                auto_launch: false,
                executable: None,
                ..obs
            })?;
            Ok(())
        })?;
        target
            .conn
            .close()
            .map_err(|_| StorageError::LegacyDestination)?;
        Ok(())
    }

    fn portable_row<T: serde::de::DeserializeOwned + Default>(
        &self,
        sql: &'static str,
    ) -> Result<T, StorageError> {
        match self
            .conn
            .query_row(sql, [], |r| r.get::<_, String>(0))
            .optional()?
        {
            Some(row) => Ok(serde_json::from_str(&row)?),
            None => Ok(T::default()),
        }
    }

    fn copy_managed_sounds(&self, target: &mut Self) -> Result<(), StorageError> {
        let assets = self.assets()?;
        if !assets.is_empty() {
            directory(&self.data_dir.join("assets"))?;
        }
        for asset in assets {
            let name = Path::new(&asset.relative_path);
            let Some(stem) = name.file_stem().and_then(|s| s.to_str()) else {
                return Err(BAD);
            };
            let file_id = Uuid::parse_str(stem).map_err(|_| BAD)?;
            // Replacing a sound changes its file UUID but not its stable rule ID.
            let relative = format!("assets/{file_id}.{}", validated_extension(name)?);
            if relative != asset.relative_path
                || asset.bytes > MAX_ASSET_BYTES
                || Uuid::parse_str(&asset.id).is_err()
            {
                return Err(BAD);
            }
            let file = read_only(&self.data_dir.join(&relative))?;
            if file.metadata()?.len() != asset.bytes {
                return Err(BAD);
            }
            let dest = target.data_dir.join(&relative);
            let write = |_| StorageError::LegacyDestination;
            let mut out = fs::File::create_new(&dest).map_err(write)?;
            let copied = io::copy(&mut file.take(asset.bytes), &mut out).map_err(write)?;
            out.sync_all().map_err(write)?;
            drop(out);
            if copied != asset.bytes
                || file_sha256(&dest).map_err(|_| StorageError::LegacyDestination)? != asset.sha256
            {
                return Err(BAD);
            }
            target
                .conn
                .execute(
                    "INSERT INTO assets(id,name,relative_path,sha256,bytes) VALUES(?1,?2,?3,?4,?5)",
                    params![
                        asset.id,
                        asset.name,
                        relative,
                        asset.sha256,
                        asset.bytes as i64
                    ],
                )
                .map_err(|_| StorageError::LegacyDestination)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::{Replacement, SoundRule};

    #[test]
    fn stages_validated_settings_and_sounds_without_accounts_or_external_files() {
        let tmp = tempfile::tempdir().unwrap();
        let source = tmp.path().join("旧版 #1 50%");
        let mut old = DataStore::open(&source).unwrap();
        old.save_connection(&ServiceConnection {
            id: "local".into(),
            name: "自选服务".into(),
            settings: ConnectionSettings::Dots {
                endpoint: "http://127.0.0.1:9881".into(),
                timeout_secs: 30,
            },
            has_credential: false,
        })
        .unwrap();
        old.conn
            .execute(
                "UPDATE connections SET protected_credential=x'01234567'",
                [],
            )
            .unwrap();
        old.conn
            .execute(
                "INSERT INTO protected_secrets(key,protected_value) VALUES('fixture',x'09876543')",
                [],
            )
            .unwrap();
        let voice = VoicePreset {
            id: "moon".into(),
            name: "晚安".into(),
            connection_id: "local".into(),
            provider: Provider::Dots,
            voice_id: "月".into(),
            speed: 1.1,
            volume: 0.8,
            sovits: None,
        };
        let sample = tmp.path().join("sample.wav");
        fs::write(&sample, b"test audio bytes").unwrap();
        let profile = ReferenceProfile {
            connection_id: "local".into(),
            role: ReferenceRole::Dots { role: "月".into() },
            audio_path: sample.to_string_lossy().into_owned(),
            reference_text: String::new(),
            reference_language: String::new(),
            text_language: String::new(),
            text_free: false,
        };
        old.save_dots_voice(&voice, &profile).unwrap();
        let sound = old.import_asset(&sample, "风铃").unwrap();
        let sound = old.replace_asset(&sound.id, &sample).unwrap();
        fs::remove_file(&sample).unwrap(); // references remain paths, even if disconnected
        old.save_binding(
            "b",
            &VoiceBinding {
                platform: "bilibili".into(),
                user_id: Some(42),
                user_name: None,
                legacy_user_name: None,
                preset_id: voice.id.clone(),
                enabled: true,
            },
        )
        .unwrap();
        let mut rules = RuleSet {
            default_preset_id: Some(voice.id),
            ..Default::default()
        };
        rules.sounds.push(SoundRule {
            trigger: "欢迎".into(),
            asset_id: sound.id.clone(),
        });
        rules.emote_words.push(Replacement {
            from: "[doge]".into(),
            to: "狗头".into(),
        });
        old.save_rules(&rules).unwrap();
        old.save_live_settings(&LiveSettings {
            room_id: Some(77),
            ..Default::default()
        })
        .unwrap();
        old.save_desktop_preferences(&DesktopPreferences {
            language: LanguagePreference::English,
            appearance: AppearancePreference::Light,
            master_volume: 0.47,
            authenticated: true,
            broadcaster_uid: Some(111),
            onboarding_done: true,
            ..Default::default()
        })
        .unwrap();
        old.save_obs_settings(&ObsSettings {
            enabled: true,
            port: 4567,
            auto_launch: true,
            ..Default::default()
        })
        .unwrap();
        let overlay = OverlaySettings {
            enabled: true,
            token: "f".repeat(32),
            names: OverlayNames::None,
            title: "轻轻听".into(),
            ..Default::default()
        };
        old.save_overlay_settings(&overlay).unwrap();
        let mut export = old.export_configuration().unwrap();
        export.connections[0].has_credential = false;
        drop(old);
        let before = file_sha256(&source.join(DB)).unwrap();
        let dest = tempfile::tempdir_in(tmp.path()).unwrap();
        DataStore::stage_portable_settings(&source, dest.path()).unwrap();
        assert_eq!(before, file_sha256(&source.join(DB)).unwrap());
        for path in [&source, dest.path()] {
            for suffix in ["-journal", "-shm", "-wal"] {
                assert!(!path.join(format!("{DB}{suffix}")).exists());
            }
        }
        let next = DataStore::open(dest.path()).unwrap();
        assert_eq!(next.export_configuration().unwrap(), export);
        assert_eq!(next.reference_profiles("local").unwrap(), [profile]);
        assert_eq!(next.assets().unwrap().len(), 1);
        assert_eq!(
            fs::read(next.asset_path(&sound.id).unwrap()).unwrap(),
            b"test audio bytes"
        );
        let prefs = next.load_desktop_preferences().unwrap();
        assert_eq!(prefs.master_volume, 0.47);
        assert!(prefs.onboarding_done && prefs.native_welcome_dismissed);
        assert_eq!(prefs.appearance, AppearancePreference::Light);
        assert_eq!(prefs.language, LanguagePreference::English);
        assert!(!prefs.authenticated && prefs.broadcaster_uid.is_none());
        let obs = next.load_obs_settings().unwrap();
        assert_eq!(obs.port, 4567);
        assert!(!obs.enabled && !obs.auto_launch && obs.executable.is_none());
        assert_eq!(
            next.load_overlay_settings().unwrap(),
            OverlaySettings {
                enabled: false,
                token: String::new(),
                ..overlay
            }
        );
        let secrets:i64=next.conn.query_row("SELECT (SELECT count(*) FROM protected_secrets) + (SELECT count(*) FROM connections WHERE protected_credential IS NOT NULL)",[],|r|r.get(0)).unwrap();
        assert_eq!(secrets, 0);
        assert!(!sample.exists());
    }

    #[test]
    fn rejects_live_source_damage_and_injected_asset_paths_without_touching_source() {
        let dir = tempfile::tempdir().unwrap();
        let mut old = DataStore::open(dir.path()).unwrap();
        let source = dir.path().join("valid.wav");
        fs::write(&source, b"old audio").unwrap();
        let asset = old.import_asset(&source, "bell").unwrap();
        let stage = || {
            let dest = tempfile::tempdir().unwrap();
            DataStore::stage_portable_settings(dir.path(), dest.path())
        };
        assert!(stage().is_err());
        drop(old);
        fs::write(dir.path().join(&asset.relative_path), b"bad audio").unwrap();
        assert!(matches!(stage(), Err(StorageError::LegacySound)));
        let old = DataStore::open(dir.path()).unwrap();
        old.conn
            .execute("UPDATE assets SET relative_path='../valid.wav'", [])
            .unwrap();
        drop(old);
        assert!(stage().is_err());
        assert_eq!(fs::read(&source).unwrap(), b"old audio");
    }

    // Simulate an interrupted Windows exit. Save only synthetic data, take
    // the snapshot while SQLite is idle, then close the fixture writer.
    #[cfg(windows)]
    fn closed_wal(legacy: &Path, shared_index: bool) {
        let writer = tempfile::tempdir().unwrap();
        let mut store = DataStore::open(writer.path()).unwrap();
        store
            .save_desktop_preferences(&DesktopPreferences {
                master_volume: 0.125,
                ..Default::default()
            })
            .unwrap();
        store
            .conn
            .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
            .unwrap();
        for v in [0.375, 0.625] {
            store
                .save_desktop_preferences(&DesktopPreferences {
                    master_volume: v,
                    onboarding_done: true,
                    authenticated: true,
                    broadcaster_uid: Some(88),
                    ..Default::default()
                })
                .unwrap();
        }
        store
            .conn
            .execute(
                "INSERT INTO protected_secrets(key,protected_value) VALUES('test-only',x'0123')",
                [],
            )
            .unwrap();
        for suffix in ["", "-wal", "-shm"] {
            if suffix == "-shm" && !shared_index {
                continue;
            }
            let file = format!("{DB}{suffix}");
            fs::copy(writer.path().join(&file), legacy.join(file)).unwrap();
        }
    }

    #[cfg(windows)]
    #[test]
    fn closed_wal_migrates_last_commit_without_mutating_or_creating_sidecars() {
        for shared_index in [true, false] {
            let tmp = tempfile::tempdir().unwrap();
            let source = tmp.path().join("旧档案 #1 50%");
            fs::create_dir(&source).unwrap();
            closed_wal(&source, shared_index);
            let fingerprint = || {
                fs::read_dir(&source)
                    .unwrap()
                    .map(|file| {
                        let f = file.unwrap();
                        (
                            f.file_name(),
                            (
                                file_sha256(&f.path()).unwrap(),
                                f.metadata().unwrap().modified().unwrap(),
                            ),
                        )
                    })
                    .collect::<BTreeMap<_, _>>()
            };
            let before = fingerprint();
            let dest = tempfile::tempdir_in(tmp.path()).unwrap();
            let result = DataStore::stage_portable_settings(&source, dest.path());
            assert_eq!(fingerprint(), before);
            result.unwrap();
            let next = DataStore::open(dest.path()).unwrap();
            let prefs = next.load_desktop_preferences().unwrap();
            assert_eq!(prefs.master_volume, 0.625);
            assert!(prefs.native_welcome_dismissed);
            assert!(!prefs.authenticated && prefs.broadcaster_uid.is_none());
            assert_eq!(
                next.conn
                    .query_row("SELECT count(*) FROM protected_secrets", [], |r| r
                        .get::<_, i64>(0))
                    .unwrap(),
                0
            );
        }
    }

    #[cfg(windows)]
    #[test]
    fn ignores_interrupted_tail_and_stale_index_but_not_a_broken_header() {
        let source = tempfile::tempdir().unwrap();
        closed_wal(source.path(), true);
        let wal = source.path().join(format!("{DB}-wal"));
        let index = source.path().join(format!("{DB}-shm"));
        fs::write(&index, b"stale index").unwrap();
        // The last commit was unrelated to settings. Cut it short.
        let mut journal = fs::read(&wal).unwrap();
        journal.truncate(journal.len() - 17);
        fs::write(&wal, &journal).unwrap();
        let dest = tempfile::tempdir().unwrap();
        DataStore::stage_portable_settings(source.path(), dest.path()).unwrap();
        let next = DataStore::open(dest.path()).unwrap();
        assert_eq!(
            next.load_desktop_preferences().unwrap().master_volume,
            0.625
        );
        assert_eq!(fs::read(&wal).unwrap(), journal);
        assert_eq!(fs::read(&index).unwrap(), b"stale index");
        for i in [0, 4, 8, 16, 24] {
            let mut invalid = journal.clone();
            invalid[i] ^= 1;
            fs::write(&wal, &invalid).unwrap();
            let dest = tempfile::tempdir().unwrap();
            assert!(matches!(
                DataStore::stage_portable_settings(source.path(), dest.path()),
                Err(StorageError::LegacyJournal)
            ));
            assert_eq!(fs::read(&wal).unwrap(), invalid);
            assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
        }
    }

    #[cfg(windows)]
    #[test]
    fn writers_and_replacement_are_excluded_for_the_entire_wal_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        closed_wal(dir.path(), false);
        let paths = [dir.path().join(DB), dir.path().join(format!("{DB}-wal"))];
        let writer = |p: &Path| fs::OpenOptions::new().write(true).open(p);
        for path in &paths {
            let _owner = writer(path).unwrap();
            assert!(
                matches!(snapshot::Snapshot::open(dir.path()), Err(StorageError::Io(e))
                if e.raw_os_error() == Some(32))
            );
        }
        let view = snapshot::Snapshot::open(dir.path()).unwrap();
        for path in &paths {
            assert_eq!(writer(path).unwrap_err().raw_os_error(), Some(32));
            assert!(fs::rename(path, dir.path().join("replacement")).is_err());
        }
        assert!(view.source.conn.is_readonly(rusqlite::MAIN_DB).unwrap());
        assert!(
            view.source
                .conn
                .execute("DELETE FROM settings", [])
                .is_err()
        );
        drop(view);
        for path in &paths {
            writer(path).unwrap();
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn pending_rollback_is_never_replayed_in_the_old_directory() {
        let source = tempfile::tempdir().unwrap();
        drop(DataStore::open(source.path()).unwrap());
        let db = source.path().join(DB);
        let journal = source.path().join(format!("{DB}-journal"));
        let before = file_sha256(&db).unwrap();
        fs::write(&journal, b"rollback pending").unwrap();
        let dest = tempfile::tempdir().unwrap();
        assert!(matches!(
            DataStore::stage_portable_settings(source.path(), dest.path()),
            Err(StorageError::LegacyJournal)
        ));
        assert_eq!(file_sha256(&db).unwrap(), before);
        assert_eq!(fs::read(&journal).unwrap(), b"rollback pending");
        assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
    }

    #[test]
    fn refuses_unknown_schemas_pending_wal_and_nonempty_destinations() {
        let old = tempfile::tempdir().unwrap();
        drop(DataStore::open(old.path()).unwrap());
        let dest = tempfile::tempdir().unwrap();
        let call = || DataStore::stage_portable_settings(old.path(), dest.path());
        let pending = old.path().join(format!("{DB}-wal"));
        fs::write(&pending, b"pending transaction").unwrap();
        assert!(call().is_err());
        assert_eq!(fs::read(&pending).unwrap(), b"pending transaction");
        fs::remove_file(&pending).unwrap();
        let marker = dest.path().join("marker");
        fs::write(&marker, b"kept").unwrap();
        assert!(call().is_err());
        assert_eq!(fs::read(&marker).unwrap(), b"kept");
        fs::remove_file(&marker).unwrap();
        Connection::open(old.path().join(DB))
            .unwrap()
            .pragma_update(None, "user_version", CURRENT_SCHEMA + 1)
            .unwrap();
        assert!(matches!(call(), Err(StorageError::UnsupportedSchema(_))));
        assert_eq!(fs::read_dir(dest.path()).unwrap().count(), 0);
    }
}
