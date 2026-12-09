//! Test-only loopback transport for the native QR lifecycle. Its fixed
//! fixtures have only phases and numeric identities: no credentials, QR
//! payloads, URLs, external provider, app controller or on-disk state.
use super::{
    Confirmation, Guide, OnboardingView, Qr, QrEvent, Read, Step, Verification, tests::press,
};
use std::{
    future::Future,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
    num::NonZeroU64,
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::oneshot,
    time::timeout,
};

const IO_BUDGET: Duration = Duration::from_secs(5);
const TEST_BUDGET: Duration = Duration::from_secs(15);

#[repr(u8)]
#[derive(Clone, Copy)]
enum Operation {
    Issue = 1,
    Scan = 2,
    Confirm = 3,
    Resolve = 4,
}

// Fixed-size fixture wire: opcode followed by unsigned big-endian UID/room.
// Phases without identities must set both to zero. Requests are one byte.
const PACKET_SIZE: usize = 17;

fn packet(operation: Operation, uid: u64, room: u64) -> [u8; PACKET_SIZE] {
    let mut bytes = [0; PACKET_SIZE];
    bytes[0] = operation as u8;
    bytes[1..9].copy_from_slice(&uid.to_be_bytes());
    bytes[9..].copy_from_slice(&room.to_be_bytes());
    bytes
}

#[derive(Clone)]
enum Update {
    Progress(QrEvent),
    Confirmed {
        uid: NonZeroU64,
        view: OnboardingView,
    },
    Verified {
        uid: NonZeroU64,
        room: NonZeroU64,
        view: OnboardingView,
    },
}

#[derive(Clone)]
struct Delivery {
    // The local Read is bound by the initiator. Wire data cannot pick a
    // generation, impersonate a different Read, or update the UI separately.
    read: Read,
    update: Update,
}

fn decode(request: Operation, bytes: [u8; PACKET_SIZE], now: Instant) -> Option<Update> {
    if bytes[0] != request as u8 {
        return None;
    }
    let uid = NonZeroU64::new(u64::from_be_bytes(bytes[1..9].try_into().ok()?));
    let room = NonZeroU64::new(u64::from_be_bytes(bytes[9..].try_into().ok()?));
    let view = OnboardingView {
        uid: uid.map(NonZeroU64::get),
        room: room.map(NonZeroU64::get),
        owner: room.and(uid).map(NonZeroU64::get),
        ..OnboardingView::default()
    };
    match (request, uid, room) {
        (Operation::Issue, None, None) => Some(Update::Progress(QrEvent::Issued {
            valid_until: now + Duration::from_secs(60),
        })),
        (Operation::Scan, None, None) => Some(Update::Progress(QrEvent::Scanned)),
        (Operation::Confirm, Some(uid), None) => Some(Update::Confirmed { uid, view }),
        (Operation::Resolve, Some(uid), Some(room)) => Some(Update::Verified { uid, room, view }),
        _ => None,
    }
}

async fn with_io_deadline<T>(future: impl Future<Output = T>) -> T {
    timeout(IO_BUDGET, future)
        .await
        .expect("synthetic QR I/O timed out")
}

async fn request(addr: SocketAddrV4, read: Read, operation: Operation, now: Instant) -> Delivery {
    assert_eq!(*addr.ip(), Ipv4Addr::LOCALHOST);
    with_io_deadline(async move {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        stream.write_u8(operation as u8).await.unwrap();
        let mut bytes = [0; PACKET_SIZE];
        stream.read_exact(&mut bytes).await.unwrap();
        let update = decode(operation, bytes, now).expect("unexpected synthetic QR response");
        Delivery { read, update }
    })
    .await
}

async fn serve(
    listener: TcpListener,
    old_room_requested: oneshot::Sender<()>,
    release_old_room: oneshot::Receiver<()>,
) {
    let mut delayed = Some((old_room_requested, release_old_room));
    let script = [
        (Operation::Issue, 0, 0),
        (Operation::Scan, 0, 0),
        (Operation::Confirm, 11, 0),
        (Operation::Resolve, 11, 71),
        (Operation::Issue, 0, 0),
        (Operation::Scan, 0, 0),
        (Operation::Confirm, 22, 0),
        (Operation::Resolve, 22, 72),
    ];
    for (at, (operation, uid, room)) in script.into_iter().enumerate() {
        let (mut stream, peer) = with_io_deadline(listener.accept()).await.unwrap();
        assert_eq!(peer.ip(), Ipv4Addr::LOCALHOST);
        assert_eq!(
            with_io_deadline(stream.read_u8()).await.unwrap(),
            operation as u8
        );
        if at == 3 {
            // The old reply cannot race ahead of Cancel: the test permits
            // delivery only after retiring A and explicitly starting B.
            let (requested, release) = delayed.take().unwrap();
            requested.send(()).unwrap();
            with_io_deadline(release).await.unwrap();
        }
        with_io_deadline(stream.write_all(&packet(operation, uid, room)))
            .await
            .unwrap();
    }
}

#[derive(Default)]
struct FixtureHost {
    committed_view: OnboardingView,
    tentative: Option<(Read, OnboardingView)>,
    ledger: Vec<(u64, u64)>,
}

impl FixtureHost {
    fn current(&mut self) -> &OnboardingView {
        if self
            .tentative
            .as_ref()
            .is_some_and(|(read, _)| read.retired())
        {
            self.tentative = None;
        }
        self.tentative
            .as_ref()
            .map_or(&self.committed_view, |(_, view)| view)
    }

    // The same owner handles egui actions and delivery. Validate the whole
    // envelope before publishing identity; make the RAM-only commit in the
    // same non-yielding call so Cancel and persist have a single order.
    fn deliver(&mut self, guide: &mut Guide, delivery: Delivery, now: Instant) -> bool {
        let Delivery { read, update } = delivery;
        match update {
            Update::Progress(event) => guide.accept(&read, event, now, self.current()),
            Update::Confirmed { uid, view } => {
                let event = QrEvent::Confirmed(Confirmation::Bili { uid: uid.get() });
                if !guide.accept(&read, event, now, &view) {
                    return false;
                }
                self.tentative = Some((read, view));
                true
            }
            Update::Verified { uid, room, view } => {
                let event = QrEvent::Verified(Verification::Bili {
                    uid: uid.get(),
                    room: room.get(),
                });
                if !guide.accept(&read, event, now, &view) {
                    return false;
                }
                self.ledger.push((uid.get(), room.get()));
                self.committed_view = view;
                self.tentative = None;
                true
            }
        }
    }
}

#[tokio::test]
async fn loopback_canceled_room_cannot_commit_and_retry_publishes_atomic_account() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
    let SocketAddr::V4(addr) = listener.local_addr().unwrap() else {
        panic!("the QR fixture must bind only IPv4 loopback");
    };
    let (old_room_requested, pending) = oneshot::channel();
    let (release, release_old_room) = oneshot::channel();
    let server = tokio::spawn(async move {
        timeout(
            TEST_BUDGET,
            serve(listener, old_room_requested, release_old_room),
        )
        .await
        .expect("synthetic QR server did not finish");
    });

    let now = Instant::now();
    let mut guide = Guide::default();
    let mut host = FixtureHost::default();
    let old = press(&mut guide, host.current(), "start", now).unwrap();
    for op in [Operation::Issue, Operation::Scan, Operation::Confirm] {
        let delivery = request(addr, old.clone(), op, now).await;
        assert!(host.deliver(&mut guide, delivery, now));
    }
    assert_eq!(host.current().uid, Some(11));
    assert!(host.current().target().is_none());
    assert!(host.ledger.is_empty());
    assert!(matches!(
        guide.status,
        Qr::Verifying(Confirmation::Bili { uid: 11 })
    ));

    let old_reply = tokio::spawn(request(addr, old.clone(), Operation::Resolve, now));
    with_io_deadline(pending).await.unwrap();
    assert!(press(&mut guide, host.current(), "cancel", now).is_none());
    assert!(old.retired());
    assert_eq!(host.current().uid, None);
    let retry = press(&mut guide, host.current(), "retry", now).unwrap();
    assert_eq!((guide.step, guide.status), (Step::Room, Qr::Generating));
    release.send(()).unwrap();
    let late = with_io_deadline(old_reply).await.unwrap();
    assert!(!host.deliver(&mut guide, late, now));
    assert!(host.ledger.is_empty());
    assert_eq!(host.current().account_scope(), (None, None));
    assert!(!retry.retired());
    assert_eq!((guide.step, guide.status), (Step::Room, Qr::Generating));

    for op in [Operation::Issue, Operation::Scan] {
        let delivery = request(addr, retry.clone(), op, now).await;
        assert!(host.deliver(&mut guide, delivery, now));
    }
    let confirm = request(addr, retry.clone(), Operation::Confirm, now).await;
    assert_eq!(host.current().uid, None);
    assert!(host.deliver(&mut guide, confirm, now));
    assert_eq!(host.current().uid, Some(22));
    assert!(host.ledger.is_empty());
    assert!(matches!(
        guide.status,
        Qr::Verifying(Confirmation::Bili { uid: 22 })
    ));

    let room = request(addr, retry, Operation::Resolve, now).await;
    assert!(host.deliver(&mut guide, room.clone(), now));
    assert!(!host.deliver(&mut guide, room, now));
    assert_eq!(host.ledger, [(22, 72)]);
    assert_eq!(host.current().target(), Some((22, 72)));
    assert_eq!((guide.step, guide.room), (Step::Voice, Some((22, 72))));
    with_io_deadline(server).await.unwrap();
}
