use super::tests::{session, view};
use super::*;
use crate::{LiveEvent, NativeRoomEntry, OfflinePreview};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

async fn with_target(test: impl AsyncFnOnce(&OfflinePreview, &ViewerTarget)) {
    let parent = tempfile::tempdir().unwrap();
    let profile = OfflinePreview::open_account_profile(Some(parent.path())).unwrap();
    {
        let mut state = profile.app.lock().unwrap();
        state.prefs.broadcast_console = true;
        state.prefs.broadcaster_uid = Some(42);
        state.bili_user_id = Some(42);
        state.store.save_bili_session(&session()).unwrap();
        let mut settings = state.store.load_live_settings().unwrap();
        settings.room_id = Some(123);
        state.store.save_live_settings(&settings).unwrap();
        state.config_snapshot = None;
    }
    let revision = profile.snapshot_since(None).unwrap()["config_revision"]
        .as_u64()
        .unwrap();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let mut updates = profile
        .enter_account_room_with(
            NativeRoomEntry {
                uid: 42,
                room: 123,
                revision,
                speech: false,
            },
            &CancellationToken::new(),
            |live, room, _| async move {
                tx.send(live.start_offline(room).await.unwrap()).unwrap();
                Ok(())
            },
        )
        .await
        .unwrap();
    let feed = rx.await.unwrap();
    feed.send(LiveEvent::danmaku(123, Some(77), "viewer", "hello"))
        .await
        .unwrap();
    let frame = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let frame = updates.frame();
            if frame.latest.is_some() {
                break frame;
            }
            assert!(updates.changed().await);
        }
    })
    .await
    .unwrap();
    let target = ViewerTarget {
        session: frame.session,
        account: 42,
        uid: 77,
        origin: crate::ViewerOrigin::History(1),
        history: frame.history.session_id,
    };
    test(&profile, &target).await;
    if updates.frame().running {
        profile.stop_account_room().await.unwrap();
    }
}

#[tokio::test]
async fn native_room_account_and_archive_must_match_before_and_after_transport() {
    with_target(async |p, t| {
        let calls = AtomicUsize::new(0);
        for wrong in [
            ViewerTarget {
                uid: 78,
                ..t.clone()
            },
            ViewerTarget {
                account: 43,
                ..t.clone()
            },
            ViewerTarget {
                history: "other".into(),
                ..t.clone()
            },
        ] {
            assert!(
                p.app
                    .run_moderation(
                        Action::Refresh,
                        wrong.uid,
                        None,
                        Some((&wrong, p.instance_id)),
                        async |_, _| panic!("stale target reached transport")
                    )
                    .await
                    .is_err()
            );
        }
        let result = p
            .app
            .run_moderation(
                Action::Refresh,
                77,
                None,
                Some((t, p.instance_id)),
                async |_, _| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    p.app.lock().unwrap().bili_profile_epoch += 1;
                    Ok(Some(view()))
                },
            )
            .await;
        assert!(result.is_err());
        let result = p
            .app
            .run_moderation(
                Action::Refresh,
                77,
                None,
                Some((t, p.instance_id)),
                async |_, _| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    p.stop_account_room().await.unwrap();
                    Ok(Some(view()))
                },
            )
            .await;
        assert!(result.is_err());
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    })
    .await;
}

#[tokio::test]
async fn native_write_uses_inspected_room_and_never_retries_a_failed_write() {
    with_target(async |p, t| {
        let scope = Some((t, p.instance_id));
        p.app
            .run_moderation(Action::Refresh, 77, None, scope, async |_, _| {
                Ok(Some(view()))
            })
            .await
            .unwrap();
        assert!(
            p.app
                .run_moderation(Action::Mute(1), 77, Some(999), scope, async |_, _| panic!(
                    "wrong room reached transport"
                ))
                .await
                .is_err()
        );
        for (action, muted) in [(Action::Mute(1), true), (Action::Unmute, false)] {
            let result = p
                .app
                .run_moderation(action, 77, Some(123), scope, async |sent, op| {
                    assert_eq!(sent, action);
                    assert_eq!(
                        (op.session.user_id(), op.target_uid, op.watched_room),
                        (42, 77, 123)
                    );
                    Ok(None)
                })
                .await
                .unwrap();
            assert_eq!(result["muted"], muted);
        }
        let calls = AtomicUsize::new(0);
        assert!(
            p.app
                .run_moderation(
                    Action::Blacklist(true),
                    77,
                    Some(123),
                    scope,
                    async |_, _| {
                        calls.fetch_add(1, Ordering::SeqCst);
                        Err(BiliError::Api(403))
                    }
                )
                .await
                .is_err()
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(
            p.app
                .run_moderation(
                    Action::Blacklist(true),
                    77,
                    Some(123),
                    scope,
                    async |_, _| panic!("failed write retried without inspection")
                )
                .await
                .is_err()
        );
    })
    .await;
}
