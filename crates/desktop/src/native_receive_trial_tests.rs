//! Offline scope and lifecycle regressions for the opt-in receive facade.
#![cfg(windows)]

use super::super::{
    NativeBiliQrAttempt, NativeBiliQrStatus, NativeLoginTrial, QrRequest, ROOM_TIMEOUT,
};
use super::{NativeReceiveError, NativeReceivePhase};
use danmakuvoice_engine::bilibili::{BiliError, BiliSession, QrPoll};
use std::{
    future::pending,
    sync::atomic::{AtomicUsize, Ordering},
};

const FIXTURE_UID: u64 = 3891;
const FIXTURE_ROOM: u64 = 72041;

fn invented_session() -> BiliSession {
    BiliSession::from_secret_payload(
        br#"{"user_id":3891,"sessdata":"invented-receive-authorization-only","bili_jct":"invented-local-only"}"#,
    )
    .unwrap()
}

async fn complete_locally(
    trial: &NativeLoginTrial,
    ticket: &NativeBiliQrAttempt,
    room: Result<u64, BiliError>,
) {
    let app = trial.receive_application();
    let token = {
        let mut state = app.lock().unwrap();
        assert!(state.native_login_trial && state.network_disabled && state.isolated_preview);
        assert_eq!(state.qr_generation, ticket.generation);
        // Supply the confirmed result to the local apply boundary. Never
        // issue/poll a QR, even with an invalid or synthetic credential.
        state.qr_busy = true;
        state.qr_cancel.clone()
    };
    let result = app
        .apply_native_bili_poll(
            QrRequest::new(app, ticket.generation),
            &token,
            Ok(QrPoll::Complete(invented_session())),
            ROOM_TIMEOUT,
            async move |_| room,
        )
        .await;
    app.finish_native_advance(ticket, result).unwrap();
}

async fn verified_trial() -> (NativeLoginTrial, NativeBiliQrAttempt) {
    let trial = NativeLoginTrial::open().unwrap();
    let ticket = trial.start().unwrap();
    complete_locally(&trial, &ticket, Ok(FIXTURE_ROOM)).await;
    assert!(matches!(
        trial.status(&ticket),
        Some(NativeBiliQrStatus::OwnRoomReady {
            uid: FIXTURE_UID,
            room: FIXTURE_ROOM
        })
    ));
    (trial, ticket)
}

fn denied(trial: &mut NativeLoginTrial, ticket: &NativeBiliQrAttempt) {
    assert!(matches!(
        trial.authorize_receive(ticket),
        Err(NativeReceiveError::Unauthorized)
    ));
}

#[tokio::test]
async fn only_the_exact_current_verified_ticket_can_authorize_receive() {
    let (mut trial, first) = verified_trial().await;
    let (mut other, foreign) = verified_trial().await;
    // Numeric identities all match; only the owned capability can qualify.
    assert_eq!(first.generation, foreign.generation);
    denied(&mut trial, &foreign);
    denied(&mut other, &first);
    assert!(trial.authorize_receive(&first).is_ok());

    let waiting = trial.start().unwrap();
    denied(&mut trial, &first);
    denied(&mut trial, &waiting);
    complete_locally(&trial, &waiting, Err(BiliError::NoOwnRoom)).await;
    assert!(matches!(
        trial.status(&waiting),
        Some(NativeBiliQrStatus::AccountSavedWithoutRoom {
            uid: FIXTURE_UID,
            ..
        })
    ));
    // A legacy room persists locally across a later account-only result.
    // It is not a reason to authorize either the old or the new ticket.
    {
        let state = trial.receive_application().lock().unwrap();
        assert_eq!(
            state.store.load_live_settings().unwrap().room_id,
            Some(FIXTURE_ROOM)
        );
    }
    denied(&mut trial, &waiting);
    denied(&mut trial, &first);

    let canceled = trial.start().unwrap();
    assert!(trial.cancel(&canceled));
    denied(&mut trial, &canceled);

    trial.close().unwrap();
    other.close().unwrap();
}

#[tokio::test]
async fn stale_receipt_between_consent_and_dispatch_never_builds_transport_or_calls_runner() {
    let (mut trial, ticket) = verified_trial().await;
    let same_app = trial.receive_application().clone(); // test-only out-of-band supersession
    let mut granted = trial.authorize_receive(&ticket).unwrap();
    assert!(granted.transport.is_none());
    assert_eq!(granted.view().phase, NativeReceivePhase::Ready);
    assert!(granted.view().page.is_none());

    let replacement = same_app.start_native_bili_qr().unwrap();
    assert_ne!(ticket.generation, replacement.generation);
    let runner_calls = AtomicUsize::new(0);
    assert_eq!(
        granted
            .start_with(async |_, _, _| {
                runner_calls.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })
            .await,
        Err(NativeReceiveError::Unauthorized)
    );
    assert_eq!(runner_calls.load(Ordering::Relaxed), 0);
    assert!(granted.transport.is_none());
    assert!(granted.view().page.is_none());
    drop(granted);
    drop(same_app);
    trial.close().unwrap();
}

#[tokio::test]
async fn ready_is_local_and_the_explicit_first_start_is_the_only_runner_dispatch() {
    let (mut trial, ticket) = verified_trial().await;
    let runner_calls = AtomicUsize::new(0);
    {
        let mut granted = trial.authorize_receive(&ticket).unwrap();
        assert!(granted.transport.is_none());
        assert_eq!(granted.view().phase, NativeReceivePhase::Ready);
        assert!(granted.view().page.is_none());

        granted
            .start_with(async |transport, room, identity| {
                assert_eq!(room, FIXTURE_ROOM);
                assert_eq!(identity.user_id(), FIXTURE_UID);
                assert!(!transport.snapshot().running);
                assert!(!transport.audience_snapshot().active);
                runner_calls.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })
            .await
            .unwrap();
        // The stub acknowledged dispatch only; that is not Connected.
        assert_eq!(granted.view().phase, NativeReceivePhase::Connecting);
        assert!(granted.view().page.is_none());
        assert_eq!(
            granted
                .start_with(async |_, _, _| {
                    runner_calls.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                })
                .await,
            Err(NativeReceiveError::AlreadyUsed)
        );
        assert_eq!(runner_calls.load(Ordering::Relaxed), 1);

        granted.stop().await.unwrap();
        assert!(granted.transport.is_none());
        assert_eq!(granted.view().phase, NativeReceivePhase::Stopped);
        assert!(granted.view().page.is_none());
    }
    trial.close().unwrap();
}

#[tokio::test]
async fn abandoning_injected_start_keeps_the_same_transport_available_for_checked_stop() {
    let (mut trial, ticket) = verified_trial().await;
    {
        let mut granted = trial.authorize_receive(&ticket).unwrap();
        let (entered, known_pending) = tokio::sync::oneshot::channel();
        let mut start = Box::pin(granted.start_with(async move |transport, _, _| {
            assert!(!transport.snapshot().running);
            entered.send(()).unwrap();
            pending::<Result<(), NativeReceiveError>>().await
        }));
        tokio::select! {
            result = &mut start => panic!("held start unexpectedly resolved: {result:?}"),
            entered = known_pending => entered.unwrap(),
        }
        drop(start);
        assert!(granted.transport.is_some());
        assert_eq!(granted.view().phase, NativeReceivePhase::Connecting);
        assert!(granted.view().page.is_none());
        granted.stop().await.unwrap();
        assert!(granted.transport.is_none());
        assert_eq!(granted.view().phase, NativeReceivePhase::Stopped);
        assert!(granted.view().page.is_none());
    }
    trial.close().unwrap();
}

#[test]
fn receive_page_projects_only_bounded_plain_text_counts_and_order() {
    use super::{NativeReceivePage, NativeReceiveRow, project_page};
    use danmakuvoice_engine::{
        live_history::{HistoryItem, HistoryPage, LiveHistory},
        model::{EventKind, LiveEmote, LiveEvent},
    };

    let mut chat = LiveEvent::danmaku(
        FIXTURE_ROOM,
        Some(FIXTURE_UID),
        &format!("名\u{202e}\u{001b}{}", "名".repeat(100)),
        &format!("文\u{2066}\n{}\u{2069}tail", "文".repeat(500)),
    );
    chat.avatar_url = Some("https://avatar.invalid/not-for-ui".into());
    chat.emotes.push(LiveEmote {
        text: "rich-emote-not-for-ui".into(),
        url: "https://emote.invalid/not-for-ui".into(),
        large: true,
    });
    chat.platform_event_id = Some("platform-id-not-for-ui".into());

    let mut gift = LiveEvent::danmaku(FIXTURE_ROOM, None, "游客", "text not shown for a gift");
    gift.kind = EventKind::Gift;
    gift.gift_name = "礼\u{202d}\r".into();
    gift.quantity = 2;

    let mut stats = LiveHistory::default().stats();
    stats.messages = 200;
    stats.session_id = "session-not-for-ui".into();
    let NativeReceivePage { messages, rows, .. } = project_page(HistoryPage {
        stats,
        items: vec![
            HistoryItem {
                sequence: 200,
                event: chat,
            },
            HistoryItem {
                sequence: 199,
                event: gift,
            },
        ],
        before: Some(199),
        has_more: true,
        viewer_messages: None,
    });
    assert_eq!(messages, 200);
    assert_eq!(rows.len(), 2);

    // No extra row fields: presentation cannot gain URL/ID fields unnoticed.
    let NativeReceiveRow {
        sequence,
        kind,
        user_name,
        text,
    } = &rows[0];
    assert_eq!((*sequence, *kind), (200, EventKind::Danmaku));
    assert_eq!(user_name, &"名".repeat(100));
    assert_eq!(text, &"文".repeat(500));
    assert_eq!((rows[1].sequence, rows[1].kind), (199, EventKind::Gift));
    assert_eq!(
        (rows[1].user_name.as_str(), rows[1].text.as_str()),
        ("游客", "礼 ×2")
    );
}

/// run_room transitions Reconnecting (backoff) -> Connecting (new handshake)
/// -> Connected. The middle transition used to hide the history for each
/// handshake, including long room-info or socket waits.
#[test]
fn retry_handshake_keeps_existing_receive_history_eligible_until_terminal() {
    use super::transport_phase;
    use danmakuvoice_engine::{
        bilibili::RoomState, live::LiveSnapshot, live_history::LiveHistory, model::LiveEvent,
    };
    let archive = LiveHistory::default();
    let connecting = RoomState::Connecting {
        room_id: FIXTURE_ROOM,
    };
    let mut current = LiveSnapshot {
        room_id: Some(FIXTURE_ROOM),
        room_state: connecting.clone(),
        running: true,
        ..Default::default()
    };
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Connecting
    );

    // A rejected packet alone is not a displayed event or proof of connection.
    current.received = 1;
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Connecting
    );

    // Also cover coalesced state publications: the worker might have received
    // real events without observing the brief Connected watch value.
    current
        .recent_events
        .push(LiveEvent::danmaku(FIXTURE_ROOM, None, "fixture", "one"));
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Reconnecting
    );
    current.recent_events.clear();

    // A prior confirmed connection without any events is still a reconnect.
    current.resolved_room_id = Some(FIXTURE_ROOM);
    current.room_state = RoomState::Reconnecting {
        room_id: FIXTURE_ROOM,
        attempt: 1,
        delay: std::time::Duration::from_secs(1),
        api_code: None,
    };
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Reconnecting
    );
    current.room_state = connecting;
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Reconnecting
    );
    current.room_state = RoomState::Connected {
        room_id: FIXTURE_ROOM,
    };
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Connected
    );

    // A prior connection cannot mask a terminal cause.
    current.room_state = RoomState::SessionExpired {
        room_id: FIXTURE_ROOM,
    };
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::SignInExpired
    );
    current.room_state = RoomState::RoomNotFound {
        room_id: FIXTURE_ROOM,
    };
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::RoomUnavailable
    );
    current.room_state = RoomState::Stopped;
    assert_eq!(
        transport_phase(&current, &archive),
        NativeReceivePhase::Stopped
    );
}
