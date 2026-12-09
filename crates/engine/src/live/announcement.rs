//! Feature-gated announcement appliance for the explicitly simulated preview.
//! Its only reply source and sink are ephemeral loopback and bounded memory.
use crate::{
    audio::{AudioWriter, test_writer},
    model::{EventKind, Provider, VoicePreset},
    playback::PlaybackExecutor,
    rules::RuleSet,
    scheduler::{self, JobExecutor, JobOrigin, JobOutcome, SchedulerHandle, SpeechJob},
    storage::{ConnectionSettings, DataStore, ServiceConnection, StorageError},
};
use async_trait::async_trait;
use serde::Deserialize;
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use thiserror::Error;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::{Mutex, watch},
    task::JoinHandle,
    time::{MissedTickBehavior, interval, timeout},
};
use tokio_util::sync::CancellationToken;

const RATE: u32 = 24_000;
pub(super) const FIXTURE_FRAMES: usize = 480;
const CALLBACK_FRAMES: usize = 120;
const MAX_RECENT: usize = 32;
const REQUEST_CAPACITY: usize = 4096;
const TEXT_PREFIX: &str = "测试播报：合成样例 ";
const VOICE: &str = "qa-announcement.wav";
const PRESET: &str = "qa-announcement";
const CONNECTION: &str = "qa-announcement-loopback";
const REQUEST_LIMIT: Duration = Duration::from_secs(2);
const JOB_LIMIT: Duration = Duration::from_secs(4);

struct HoldSignal {
    accepted: tokio::sync::oneshot::Sender<()>,
    resume: Option<tokio::sync::oneshot::Receiver<()>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnouncementOutcome {
    Played,
    Cancelled,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnnouncementReceipt {
    pub job_id: u64,
    pub event_id: String,
    pub text: String,
    pub frames: usize,
    pub pcm_verified: bool,
    pub outcome: AnnouncementOutcome,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AnnouncementSnapshot {
    /// Completion receipts, oldest retained first. A fixture has no shared
    /// store or global session ID; consumers must bind this watch to its owner.
    pub recent: Vec<AnnouncementReceipt>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum FixtureError {
    #[error("cannot prepare the isolated memory announcement")]
    Setup,
    #[error("cannot close the isolated memory announcement")]
    Shutdown,
}

pub struct MemoryAnnouncement {
    endpoint: SocketAddr,
    scheduler: SchedulerHandle,
    updates: watch::Receiver<AnnouncementSnapshot>,
    cancel: CancellationToken,
    serial: Arc<Mutex<()>>,
    provider: Option<JoinHandle<()>>,
}

impl MemoryAnnouncement {
    pub(crate) async fn start() -> Result<Self, FixtureError> {
        Self::open(None).await
    }

    #[cfg(test)]
    pub(crate) async fn start_held()
    -> Result<(Self, tokio::sync::oneshot::Receiver<()>), FixtureError> {
        let (accepted, wait) = tokio::sync::oneshot::channel();
        Ok((
            Self::open(Some(HoldSignal {
                accepted,
                resume: None,
            }))
            .await?,
            wait,
        ))
    }

    /// Pause the first synthetic response until the observer has inspected the live queue.
    pub async fn start_paused() -> Result<
        (
            Self,
            tokio::sync::oneshot::Receiver<()>,
            tokio::sync::oneshot::Sender<()>,
        ),
        FixtureError,
    > {
        let (accepted, wait) = tokio::sync::oneshot::channel();
        let (release, resume) = tokio::sync::oneshot::channel();
        let fixture = Self::open(Some(HoldSignal {
            accepted,
            resume: Some(resume),
        }))
        .await?;
        Ok((fixture, wait, release))
    }

    async fn open(hold: Option<HoldSignal>) -> Result<Self, FixtureError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(|_| FixtureError::Setup)?;
        let endpoint = listener.local_addr().map_err(|_| FixtureError::Setup)?;
        let writer = test_writer(RATE, 1, FIXTURE_FRAMES * 2);
        // The matching PCM path checks only that its bundled component exists.
        // A private, retained, non-executable file forces accidental external
        // decode attempts to fail instead of ever running any process.
        let mut sentinel = tempfile::NamedTempFile::new().map_err(|_| FixtureError::Setup)?;
        std::io::Write::write_all(&mut sentinel, b"fixture: no external decoder")
            .map_err(|_| FixtureError::Setup)?;
        let executor = PlaybackExecutor::new(writer.clone(), sentinel.path())
            .map_err(|_| FixtureError::Setup)?;
        let cancel = CancellationToken::new();
        let (tx, updates) = watch::channel(AnnouncementSnapshot::default());
        let serial = Arc::new(Mutex::new(()));
        let scheduler = scheduler::spawn(Arc::new(VerifyPlayback {
            real: executor,
            writer,
            updates: tx,
            cancel: cancel.clone(),
            serial: serial.clone(),
            _sentinel: sentinel,
        }));
        scheduler.start().await.map_err(|_| FixtureError::Setup)?;
        let provider = tokio::spawn(serve(listener, cancel.clone(), hold));
        Ok(Self {
            endpoint,
            scheduler,
            updates,
            cancel,
            serial,
            provider: Some(provider),
        })
    }

    pub fn scheduler(&self) -> SchedulerHandle {
        self.scheduler.clone()
    }

    pub fn configure_store(&self, store: &mut DataStore) -> Result<(), StorageError> {
        // The caller owns a fresh random temporary profile. No endpoint or
        // account comes from a UI argument or the old profile.
        store.save_connection(&ServiceConnection {
            id: CONNECTION.into(),
            name: "Synthetic loopback announce".into(),
            settings: ConnectionSettings::Dots {
                endpoint: format!("http://{}", self.endpoint),
                timeout_secs: 5,
            },
            has_credential: false,
        })?;
        store.save_preset(&VoicePreset {
            id: PRESET.into(),
            name: "Synthetic memory-only speech".into(),
            connection_id: CONNECTION.into(),
            provider: Provider::Dots,
            voice_id: VOICE.into(),
            speed: 1.0,
            volume: 1.0,
            sovits: None,
        })?;
        let mut rules = RuleSet {
            default_preset_id: Some(PRESET.into()),
            ..RuleSet::default()
        };
        rules.templates.danmaku = "测试播报：{message}".into();
        rules.events.entry_on = false;
        rules.events.gift_on = false;
        rules.events.free_gift_on = false;
        rules.events.super_chat_on = false;
        rules.events.guard_on = false;
        store.save_rules(&rules)
    }

    pub fn subscribe(&self) -> watch::Receiver<AnnouncementSnapshot> {
        self.updates.clone()
    }

    pub async fn stop(&mut self) -> Result<(), FixtureError> {
        self.cancel.cancel();
        let stopped = self.scheduler.stop_all().await;
        let joined = match self.provider.as_mut() {
            Some(task) => {
                let result = task.await;
                self.provider = None;
                result.is_ok()
            }
            None => true,
        };
        // StopAll silences and aborts, but its acknowledgment does not itself
        // join an executing future. Fence the single memory callback here.
        let drained = timeout(REQUEST_LIMIT, self.serial.lock()).await.is_ok();
        if joined && stopped.is_ok() && drained {
            Ok(())
        } else {
            Err(FixtureError::Shutdown)
        }
    }
}

impl Drop for MemoryAnnouncement {
    fn drop(&mut self) {
        // Both the provider and the verifying executor share this token, so
        // dropping a preview closes sockets and disallows any later requests.
        // Stop() additionally provides an acknowledgment and joins the task.
        self.cancel.cancel();
    }
}

fn parse_sequence(digits: &str) -> Option<u64> {
    let n: u64 = digits.parse().ok()?;
    (n > 0 && n <= super::synthetic::MAX_FIXTURE_EVENTS && n.to_string() == digits).then_some(n)
}

fn prepare_fixture_job(job: &SpeechJob) -> Option<(&str, &str, u64)> {
    let event = &job.preview.event;
    if job.origin != JobOrigin::Live
        || event.kind != EventKind::Danmaku
        || event.room_id != super::synthetic::FIXTURE_ROOM
        || job.preview.voice_from_binding
        || job.preview.voice.as_ref().is_none_or(|preset| {
            preset.id != PRESET
                || preset.connection_id != CONNECTION
                || preset.voice_id != VOICE
                || preset.provider != Provider::Dots
                || preset.speed != 1.0
                || preset.volume != 1.0
        })
        || job.prepared.is_none()
    {
        return None;
    }
    let id = event.platform_event_id.as_deref()?;
    let sequence = parse_sequence(id.strip_prefix("synthetic-")?)?;
    let text = job.preview.final_text.as_str();
    if parse_sequence(text.strip_prefix(TEXT_PREFIX)?)? != sequence
        || parse_sequence(event.message.strip_prefix("合成样例 ")?)? != sequence
    {
        return None;
    }
    Some((id, text, sequence))
}

fn sample_for(sequence: u64, index: usize) -> i16 {
    let gain = 4096 + sequence as i16;
    if (index / 12).is_multiple_of(2) {
        gain
    } else {
        -gain
    }
}

fn body_for(sequence: u64) -> Vec<u8> {
    let count = (FIXTURE_FRAMES * 2) as u32;
    let mut out = Vec::with_capacity(44 + count as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + count).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&count.to_le_bytes());
    for index in 0..FIXTURE_FRAMES {
        out.extend_from_slice(&sample_for(sequence, index).to_le_bytes());
    }
    out
}

struct VerifyPlayback {
    real: PlaybackExecutor,
    writer: AudioWriter,
    updates: watch::Sender<AnnouncementSnapshot>,
    cancel: CancellationToken,
    serial: Arc<Mutex<()>>,
    _sentinel: tempfile::NamedTempFile,
}

struct Publish<'a> {
    state: &'a watch::Sender<AnnouncementSnapshot>,
    receipt: Option<AnnouncementReceipt>,
}

impl Publish<'_> {
    fn finish(&mut self, outcome: AnnouncementOutcome) {
        if let Some(mut receipt) = self.receipt.take() {
            receipt.outcome = outcome;
            receipt.pcm_verified = outcome == AnnouncementOutcome::Played;
            self.state.send_modify(|snapshot| {
                if snapshot.recent.len() == MAX_RECENT {
                    snapshot.recent.remove(0);
                }
                snapshot.recent.push(receipt);
            });
        }
    }
}

impl Drop for Publish<'_> {
    fn drop(&mut self) {
        self.finish(AnnouncementOutcome::Cancelled);
    }
}

#[async_trait]
impl JobExecutor for VerifyPlayback {
    async fn execute(
        &self,
        job: SpeechJob,
        cancel: CancellationToken,
    ) -> Result<JobOutcome, String> {
        let Some((id, text, sequence)) = prepare_fixture_job(&job) else {
            return Err("unexpected synthetic announcement input".into());
        };
        let job_id = job.id;
        // An abort and replacement may overlap at an await. Old and new
        // consumers must never take frames from the common memory ring.
        let _reader = self.serial.lock().await;
        let mut publish = Publish {
            state: &self.updates,
            receipt: Some(AnnouncementReceipt {
                job_id,
                event_id: id.into(),
                text: text.into(),
                frames: 0,
                pcm_verified: false,
                outcome: AnnouncementOutcome::Cancelled,
            }),
        };
        let played = self.real.execute(job, cancel.clone());
        tokio::pin!(played);
        let mut callback = interval(Duration::from_millis(5));
        callback.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut correct = true;
        let mut frames = 0usize;
        let mut target = [0.0f32; CALLBACK_FRAMES];
        let play = async {
            loop {
                tokio::select! {
                    biased;
                    _ = cancel.cancelled() => break None,
                    _ = self.cancel.cancelled() => break None,
                    result = &mut played => break Some(result),
                    _ = callback.tick() => {
                        let count = self.writer.queued_samples().min(target.len());
                        if count == 0 || self.writer.progress().job_id != job_id {
                            continue;
                        }
                        // Only play() writes this job's ring; we do not poll it
                        // concurrently here. Read exactly the available frames
                        // rather than hiding unexpected zeros as underflow.
                        self.writer.fill_fixture_output(&mut target[..count]);
                        for sample in &target[..count] {
                            let expected = f32::from(sample_for(sequence, frames)) / 32768.0;
                            correct &= frames < FIXTURE_FRAMES && sample.to_bits() == expected.to_bits();
                            frames = frames.saturating_add(1);
                        }
                        publish.receipt.as_mut().expect("pending receipt").frames = frames;
                    }
                }
            }
        };
        match timeout(JOB_LIMIT, play).await {
            _ if cancel.is_cancelled() || self.cancel.is_cancelled() => {
                Err("synthetic announcement cancelled".into())
            }
            // JobOutcome has no variants. The only permitted success is
            // ordinary completion, not an alternate-route notice.
            Ok(Some(Ok(outcome)))
                if correct
                    && frames == FIXTURE_FRAMES
                    && outcome.detail == JobOutcome::default().detail =>
            {
                publish.finish(AnnouncementOutcome::Played);
                Ok(outcome)
            }
            Ok(None) => Err("synthetic announcement cancelled".into()),
            _ => {
                publish.finish(AnnouncementOutcome::Failed);
                Err("synthetic announcement PCM verification failed".into())
            }
        }
    }

    fn invalidate(&self, id: u64) {
        self.real.invalidate(id);
    }
}

#[derive(Deserialize)]
struct FixtureRequest {
    text: String,
    voice: String,
}

fn request_sequence(buf: &[u8]) -> Result<Option<u64>, ()> {
    let Some(headers) = buf.windows(4).position(|w| w == b"\r\n\r\n") else {
        return Ok(None);
    };
    let header = std::str::from_utf8(&buf[..headers]).map_err(|_| ())?;
    let mut lines = header.split("\r\n");
    if lines.next() != Some("POST /tts/stream HTTP/1.1") {
        return Err(());
    }
    let mut size = None;
    for (key, value) in lines.filter_map(|line| line.split_once(':')) {
        if key.eq_ignore_ascii_case("content-length") {
            let value: usize = value.trim().parse().map_err(|_| ())?;
            if size.replace(value).is_some() {
                return Err(());
            }
        } else if key.eq_ignore_ascii_case("transfer-encoding") {
            return Err(());
        }
    }
    let head_size = headers + 4;
    let size = size.ok_or(())?;
    if size == 0 || size > REQUEST_CAPACITY - head_size {
        return Err(());
    }
    let data = &buf[head_size..];
    if data.len() < size {
        return Ok(None);
    }
    if data.len() != size {
        return Err(());
    }
    let request: FixtureRequest = serde_json::from_slice(data).map_err(|_| ())?;
    if request.voice != VOICE {
        return Err(());
    }
    let digits = request.text.strip_prefix(TEXT_PREFIX).ok_or(())?;
    Ok(Some(parse_sequence(digits).ok_or(())?))
}

async fn read_sequence(socket: &mut TcpStream) -> Option<u64> {
    let mut request = [0u8; REQUEST_CAPACITY];
    let mut len = 0;
    while len < request.len() {
        let read = socket.read(&mut request[len..]).await.ok()?;
        if read == 0 {
            break;
        }
        len += read;
        if let Some(n) = request_sequence(&request[..len]).ok()? {
            return Some(n);
        }
    }
    None
}

async fn serve(listener: TcpListener, cancel: CancellationToken, mut hold: Option<HoldSignal>) {
    loop {
        let accepted = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            result = listener.accept() => result,
        };
        let Ok((mut socket, peer)) = accepted else {
            break;
        };
        if !peer.ip().is_loopback() {
            continue;
        }
        let sequence = tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            result = timeout(REQUEST_LIMIT, read_sequence(&mut socket)) => result.ok().flatten(),
        };
        let Some(sequence) = sequence else { continue };
        if let Some(hold) = hold.take() {
            let _ = hold.accepted.send(());
            match hold.resume {
                Some(resume) => tokio::select! {
                    _ = cancel.cancelled() => break,
                    result = resume => if result.is_err() {break;},
                },
                None => {
                    cancel.cancelled().await;
                    break;
                }
            }
        }
        let wave = body_for(sequence);
        let header = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            wave.len()
        );
        let write = async {
            socket.write_all(header.as_bytes()).await?;
            socket.write_all(&wave).await
        };
        tokio::select! {
            biased;
            _ = cancel.cancelled() => break,
            _ = timeout(REQUEST_LIMIT, write) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accept_only_bounded_exact_fixture_text_voice_and_route() {
        fn packet(path: &str, text: &str, voice: &str) -> Vec<u8> {
            let data = serde_json::json!({"text": text, "voice": voice}).to_string();
            format!(
                "POST {path} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{data}",
                data.len()
            )
            .into_bytes()
        }
        let valid = packet("/tts/stream", "测试播报：合成样例 12", VOICE);
        assert_eq!(request_sequence(&valid), Ok(Some(12)));
        assert_eq!(request_sequence(&valid[..valid.len() - 1]), Ok(None));
        for wrong in [
            packet("/tts", "测试播报：合成样例 12", VOICE),
            packet("/tts/stream", "测试播报：合成样例 012", VOICE),
            packet("/tts/stream", "测试播报：合成样例 0", VOICE),
            packet("/tts/stream", "测试播报：合成样例 1025", VOICE),
            packet("/tts/stream", "测试播报：合成样例 12", "custom"),
            b"POST /tts/stream HTTP/1.1\r\nContent-Length: 1\r\nContent-Length: 2\r\n\r\n".to_vec(),
            b"POST /tts/stream HTTP/1.1\r\nContent-Length: 99999999999\r\n\r\n".to_vec(),
        ] {
            assert_eq!(request_sequence(&wrong), Err(()));
        }
    }
}
