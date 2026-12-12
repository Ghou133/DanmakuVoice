//! CPAL output. Its callback only dequeues ready samples and applies master gain.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_queue::ArrayQueue;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use thiserror::Error;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;

// The output ring holds at most two seconds. If the callback cannot consume
// anything for this long, keeping FFmpeg and the TTS request alive would leave
// the current queue slot stuck indefinitely.
const OUTPUT_STALL_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputSelection {
    Default,
    Named(String),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("没有可用的音频输出设备 [DV-A01]")]
    NoDevice,
    #[error("找不到音频输出设备：{0} [DV-A02]")]
    DeviceNotFound(String),
    #[error("同名音频设备不止一个：{0} [DV-A03]")]
    AmbiguousDevice(String),
    #[error("音频设备操作失败：{0} [DV-A04]")]
    Backend(#[from] cpal::Error),
    #[error("设备不支持的采样格式：{0:?} [DV-A05]")]
    UnsupportedSampleFormat(cpal::SampleFormat),
    #[error("播放已取消")]
    Cancelled,
    #[error("音频输出设备已断开 [DV-A07]")]
    Disconnected,
    #[error("输出设备连续 5 秒未消耗音频 [DV-A08]")]
    Stalled,
}

impl AudioError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NoDevice => "DV-A01",
            Self::DeviceNotFound(_) => "DV-A02",
            Self::AmbiguousDevice(_) => "DV-A03",
            Self::Backend(_) => "DV-A04",
            Self::UnsupportedSampleFormat(_) => "DV-A05",
            Self::Cancelled => "DV-A06",
            Self::Disconnected => "DV-A07",
            Self::Stalled => "DV-A08",
        }
    }
}

const MAX_FRAME_CHANNELS: usize = 16;

#[derive(Clone, Copy)]
struct TaggedFrame<const N: usize = MAX_FRAME_CHANNELS> {
    generation: u64,
    values: [f32; N],
}

// Ring capacity is counted in complete device frames, regardless of width.
// Never enqueue channels independently: underruns and cancellation must not
// shift the next stereo or multichannel frame.
enum FrameRing {
    Compact(ArrayQueue<TaggedFrame<2>>),
    Wide(ArrayQueue<TaggedFrame<MAX_FRAME_CHANNELS>>),
}

impl FrameRing {
    fn new(channels: usize, capacity: usize) -> Self {
        if channels <= 2 {
            Self::Compact(ArrayQueue::new(capacity))
        } else {
            Self::Wide(ArrayQueue::new(capacity))
        }
    }

    fn len(&self) -> usize {
        match self {
            Self::Compact(queue) => queue.len(),
            Self::Wide(queue) => queue.len(),
        }
    }

    fn clear(&self) {
        match self {
            Self::Compact(queue) => while queue.pop().is_some() {},
            Self::Wide(queue) => while queue.pop().is_some() {},
        }
    }

    // Direct test injections and capture; production producers/callbacks
    // dispatch once per submitted block, never expand a compact frame.
    #[cfg(test)]
    fn push(&self, frame: TaggedFrame) -> Result<(), ()> {
        match self {
            Self::Compact(q) => q
                .push(TaggedFrame {
                    generation: frame.generation,
                    values: [frame.values[0], frame.values[1]],
                })
                .map_err(|_| ()),
            Self::Wide(q) => q.push(frame).map_err(|_| ()),
        }
    }
}

struct Shared {
    /// Serialize job activation/invalidation and per-block producer progress.
    /// The CPAL callback never takes this lock.
    control: Mutex<()>,
    channels: usize,
    samples: FrameRing,
    active_job: AtomicU64,
    /// Internal ownership token; reactivating the same public job also rotates it.
    generation: AtomicU64,
    /// Published only by the single callback for this stream.
    played_generation: AtomicU64,
    volume_bits: AtomicU32,
    disconnected: AtomicBool,
    underruns: AtomicU64,
    /// Samples written into callback buffers for played_generation. The
    /// callback is the only writer; control changes never reset its counter.
    played_samples: AtomicU64,
    /// Samples of the active job that entered the bounded device queue.
    pushed_samples: AtomicU64,
}

// A producer can be preempted between pushing a frame and publishing its
// count. Batch that count per ready chunk or full-ring wait, and validate its
// generation under the existing control lock. No per-frame counter RMW and
// the callback never takes this lock.
struct PendingPushCount<'a> {
    shared: &'a Shared,
    generation: u64,
    samples: u64,
}

impl PendingPushCount<'_> {
    fn flush(&mut self) {
        let samples = std::mem::take(&mut self.samples);
        if samples == 0 {
            return;
        }
        let _control = self
            .shared
            .control
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if self.shared.generation.load(Ordering::Relaxed) == self.generation {
            self.shared
                .pushed_samples
                .fetch_add(samples, Ordering::Release);
        }
    }
}

impl Drop for PendingPushCount<'_> {
    fn drop(&mut self) {
        self.flush();
    }
}

/// Callback-side position of the job that currently owns the device queue.
/// `played` is what entered a device callback buffer, not proof of physical
/// playback; `queued` is decoded audio still
/// waiting in the ring. Synthesis may still be streaming, so the total length
/// is not known until the job finishes.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OutputProgress {
    pub job_id: u64,
    pub played_ms: u64,
    pub queued_ms: u64,
}

/// Cloneable writer used by the async decode task; capacity is fixed at open.
#[derive(Clone)]
pub struct AudioWriter {
    shared: Arc<Shared>,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Samples the callback position without keeping the output queue alive.
#[derive(Clone, Debug)]
pub struct AudioProgressReader {
    shared: std::sync::Weak<Shared>,
    sample_rate: u32,
    channels: u16,
}

impl AudioProgressReader {
    /// Readers sharing the same output clock observe new samples in place.
    pub fn same_clock(&self, other: &Self) -> bool {
        self.shared.ptr_eq(&other.shared)
            && self.sample_rate == other.sample_rate
            && self.channels == other.channels
    }

    pub fn fraction_for(&self, job_id: u64) -> Option<f32> {
        let writer = AudioWriter {
            shared: self.shared.upgrade()?,
            sample_rate: self.sample_rate,
            channels: self.channels,
        };
        let progress = writer.progress();
        let total_ms = progress.played_ms as f64 + progress.queued_ms as f64;
        (progress.job_id == job_id && total_ms > 0.0)
            .then(|| (progress.played_ms as f64 / total_ms) as f32)
    }
}

impl AudioWriter {
    pub fn progress_reader(&self) -> AudioProgressReader {
        AudioProgressReader {
            shared: Arc::downgrade(&self.shared),
            sample_rate: self.sample_rate,
            channels: self.channels,
        }
    }

    pub(crate) fn activate_for(
        &self,
        job_id: u64,
        cancel: &CancellationToken,
    ) -> Result<(), AudioError> {
        let _control = self
            .shared
            .control
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if cancel.is_cancelled() {
            return Err(AudioError::Cancelled);
        }
        if self.disconnected() {
            return Err(AudioError::Disconnected);
        }
        self.activate_unlocked(job_id);
        Ok(())
    }

    pub fn activate(&self, job_id: u64) {
        let _control = self
            .shared
            .control
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        self.activate_unlocked(job_id);
    }

    fn activate_unlocked(&self, job_id: u64) {
        self.shared.active_job.store(0, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
        self.shared.samples.clear();
        self.shared.pushed_samples.store(0, Ordering::Release);
        self.shared.active_job.store(job_id, Ordering::Release);
    }

    /// Lock-free read for display only. A fallback route re-activates the
    /// same job id, which restarts its position from zero.
    pub fn progress(&self) -> OutputProgress {
        let generation = self.shared.generation.load(Ordering::Acquire);
        let job_id = self.shared.active_job.load(Ordering::Acquire);
        if job_id == 0 || self.disconnected() {
            return OutputProgress::default();
        }
        let played = if self.shared.played_generation.load(Ordering::Acquire) == generation {
            self.shared.played_samples.load(Ordering::Acquire)
        } else {
            0
        };
        let pushed = self.shared.pushed_samples.load(Ordering::Acquire);
        // Don't combine an owner's identity with another activation's counts.
        if self.shared.generation.load(Ordering::Acquire) != generation
            || self.shared.active_job.load(Ordering::Acquire) != job_id
            || self.disconnected()
        {
            return OutputProgress::default();
        }
        let per_second = u64::from(self.sample_rate.max(1)) * u64::from(self.channels.max(1));
        OutputProgress {
            job_id,
            played_ms: played.saturating_mul(1000) / per_second,
            queued_ms: pushed.saturating_sub(played).saturating_mul(1000) / per_second,
        }
    }

    /// Stop all playback on this stream without draining the queue under the
    /// caller's control lock. A later activation clears the fixed-size ring;
    /// shutdown or device replacement simply drops its scalar frames.
    pub fn cancel_active(&self) {
        let _control = self
            .shared
            .control
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        self.shared.active_job.store(0, Ordering::Release);
        self.shared.generation.fetch_add(1, Ordering::AcqRel);
    }

    /// Invalidate only this job. Do not render its late frames. Leave the
    /// backlog for the next non-realtime activation (or stream drop), instead
    /// of draining it on the callback or Stop paths.
    /// A late guard drop for a different job cannot stop the replacement.
    pub fn deactivate_if(&self, job_id: u64) {
        let _control = self
            .shared
            .control
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if self
            .shared
            .active_job
            .compare_exchange(job_id, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            self.shared.generation.fetch_add(1, Ordering::AcqRel);
        }
    }

    pub fn set_master_volume(&self, value: f32) {
        self.shared
            .volume_bits
            .store(value.clamp(0.0, 2.0).to_bits(), Ordering::Relaxed);
    }

    pub fn disconnected(&self) -> bool {
        self.shared.disconnected.load(Ordering::Acquire)
    }
    /// Counts callbacks whose software ring ran empty while a job owned it.
    /// Includes ordinary waits before the first PCM, gaps between parts, and
    /// silence padding the last callback; this does not measure audible glitches.
    pub fn underruns(&self) -> u64 {
        self.shared.underruns.load(Ordering::Relaxed)
    }
    /// Pending output for an active owner on this usable stream. Revoked
    /// frames can remain in the ring without being queued for playback.
    pub fn queued_samples(&self) -> usize {
        if !can_render(&self.shared) {
            0
        } else {
            self.shared.samples.len() * self.shared.channels
        }
    }

    /// Backpressure is on the producer, never the CPAL callback. The caller
    /// must supply samples already converted to this device's rate/channels.
    pub async fn push_interleaved(
        &self,
        job_id: u64,
        samples: &[f32],
        cancel: &CancellationToken,
    ) -> Result<(), AudioError> {
        self.push_interleaved_inner(job_id, samples, cancel, OUTPUT_STALL_TIMEOUT, None)
            .await
    }

    /// Record whether this specific speech fragment reached the ring. The
    /// marker belongs to its FFmpeg task, so a late chunk from a cancelled
    /// prior job cannot alter the next job's fallback decision.
    pub(crate) async fn push_interleaved_marked(
        &self,
        job_id: u64,
        samples: &[f32],
        cancel: &CancellationToken,
        progress: &AtomicBool,
    ) -> Result<(), AudioError> {
        self.push_interleaved_inner(
            job_id,
            samples,
            cancel,
            OUTPUT_STALL_TIMEOUT,
            Some(progress),
        )
        .await
    }

    #[cfg(test)]
    async fn push_interleaved_with_stall_timeout(
        &self,
        job_id: u64,
        samples: &[f32],
        cancel: &CancellationToken,
        stall_timeout: Duration,
    ) -> Result<(), AudioError> {
        self.push_interleaved_inner(job_id, samples, cancel, stall_timeout, None)
            .await
    }

    async fn push_interleaved_inner(
        &self,
        job_id: u64,
        samples: &[f32],
        cancel: &CancellationToken,
        stall_timeout: Duration,
        progress: Option<&AtomicBool>,
    ) -> Result<(), AudioError> {
        match &self.shared.samples {
            FrameRing::Compact(q) => {
                self.push_frames(q, job_id, samples, cancel, stall_timeout, progress)
                    .await
            }
            FrameRing::Wide(q) => {
                self.push_frames(q, job_id, samples, cancel, stall_timeout, progress)
                    .await
            }
        }
    }

    async fn push_frames<const N: usize>(
        &self,
        queue: &ArrayQueue<TaggedFrame<N>>,
        job_id: u64,
        samples: &[f32],
        cancel: &CancellationToken,
        stall_timeout: Duration,
        progress: Option<&AtomicBool>,
    ) -> Result<(), AudioError> {
        let generation = self.shared.generation.load(Ordering::Acquire);
        if job_id == 0 || self.shared.active_job.load(Ordering::Acquire) != job_id {
            return Err(AudioError::Cancelled);
        }
        let channels = self.shared.channels;
        let mut pending = PendingPushCount {
            shared: &self.shared,
            generation,
            samples: 0,
        };
        let mut marked_progress = false;
        for chunk in samples.chunks(channels) {
            let mut values = [0.0f32; N];
            for (slot, value) in values.iter_mut().zip(chunk.iter()) {
                *slot = if value.is_finite() {
                    value.clamp(-1.0, 1.0)
                } else {
                    0.0
                };
            }
            let frame = TaggedFrame { generation, values };
            let mut stalled_since = None;
            loop {
                if cancel.is_cancelled()
                    || self.shared.generation.load(Ordering::Acquire) != generation
                {
                    return Err(AudioError::Cancelled);
                }
                if self.disconnected() {
                    return Err(AudioError::Disconnected);
                }
                if queue.push(frame).is_ok() {
                    pending.samples += channels as u64;
                    if !marked_progress {
                        if let Some(progress) = progress {
                            progress.store(true, Ordering::Release);
                        }
                        marked_progress = true;
                    }
                    break;
                }
                pending.flush();
                // Normal PCM enqueue does not need a clock read per sample.
                // Start the stall timer only when the bounded ring is full.
                if stalled_since.get_or_insert_with(Instant::now).elapsed() >= stall_timeout {
                    return Err(self.stall_for_generation(generation, cancel));
                }
                tokio::select! {
                    _ = cancel.cancelled() => return Err(AudioError::Cancelled),
                    _ = tokio::time::sleep(Duration::from_millis(3)) => {},
                }
            }
        }
        Ok(())
    }

    // A timeout from an old producer/drain must not disconnect a replacement
    // that reused the public job ID while the waiter was descheduled.
    fn stall_for_generation(&self, generation: u64, cancel: &CancellationToken) -> AudioError {
        let _control = self
            .shared
            .control
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if cancel.is_cancelled() || self.shared.generation.load(Ordering::Relaxed) != generation {
            return AudioError::Cancelled;
        }
        self.shared.disconnected.store(true, Ordering::Release);
        AudioError::Stalled
    }

    pub async fn wait_until_drained(
        &self,
        job_id: u64,
        cancel: &CancellationToken,
    ) -> Result<(), AudioError> {
        self.wait_until_drained_with_stall_timeout(job_id, cancel, OUTPUT_STALL_TIMEOUT)
            .await
    }

    async fn wait_until_drained_with_stall_timeout(
        &self,
        job_id: u64,
        cancel: &CancellationToken,
        stall_timeout: Duration,
    ) -> Result<(), AudioError> {
        let generation = self.shared.generation.load(Ordering::Acquire);
        if job_id == 0 || self.shared.active_job.load(Ordering::Acquire) != job_id {
            return Err(AudioError::Cancelled);
        }
        let mut previous_len = self.shared.samples.len();
        let mut last_progress = Instant::now();
        loop {
            if cancel.is_cancelled() || self.shared.generation.load(Ordering::Acquire) != generation
            {
                return Err(AudioError::Cancelled);
            }
            if self.disconnected() {
                return Err(AudioError::Disconnected);
            }
            let remaining = self.shared.samples.len();
            if remaining == 0 {
                return Ok(());
            }
            if remaining < previous_len {
                last_progress = Instant::now();
            } else if last_progress.elapsed() >= stall_timeout {
                return Err(self.stall_for_generation(generation, cancel));
            }
            previous_len = remaining;
            tokio::select! {
                _ = cancel.cancelled() => return Err(AudioError::Cancelled),
                _ = tokio::time::sleep(Duration::from_millis(5)) => {},
            }
        }
    }
}

pub struct AudioOutput {
    _stream: cpal::Stream,
    pub writer: AudioWriter,
    pub device_name: String,
    default_route: Option<DefaultRouteIdentity>,
}

pub fn enumerate_devices() -> Result<Vec<DeviceInfo>, AudioError> {
    let host = cpal::default_host();
    let default_id = current_default_id();
    let mut result = Vec::new();
    for device in host.output_devices()? {
        let name = device
            .description()
            .map(|description| description.name().to_owned())
            .unwrap_or_else(|_| "未知设备".into());
        result.push(DeviceInfo {
            is_default: default_id
                .as_ref()
                .is_some_and(|id| device.id().ok().as_ref() == Some(id)),
            name,
        });
    }
    Ok(result)
}

/// Cheap read-only probe for a configured default output route. Requiring a
/// DeviceId here would reject drivers that can open a stream but cannot report
/// an identity.
pub fn default_output_available() -> bool {
    cpal::default_host()
        .default_output_device()
        .is_some_and(|device| device.default_output_config().is_ok())
}

fn current_default_id() -> Option<cpal::DeviceId> {
    cpal::default_host().default_output_device()?.id().ok()
}

impl AudioOutput {
    /// A default output selection follows Windows' current default device.
    /// Prefer device identities; use the display name only when the driver
    /// cannot report an ID. A missing default needs a reopen, while failed
    /// metadata reads alone must not cause a repeated reconnect loop.
    pub fn default_device_changed(&self) -> bool {
        let Some(route) = &self.default_route else {
            return false;
        };
        let Some(current) = cpal::default_host().default_output_device() else {
            return true;
        };
        route.changed(current.id().ok(), || current.description().ok())
    }

    pub fn open(selection: &OutputSelection, master_volume: f32) -> Result<Self, AudioError> {
        let host = cpal::default_host();
        let device = match selection {
            OutputSelection::Default => host.default_output_device().ok_or(AudioError::NoDevice)?,
            OutputSelection::Named(name) => {
                let mut matches = host.output_devices()?.filter(|device| {
                    device
                        .description()
                        .ok()
                        .as_ref()
                        .map(|description| description.name())
                        == Some(name.as_str())
                });
                let first = matches
                    .next()
                    .ok_or_else(|| AudioError::DeviceNotFound(name.clone()))?;
                if matches.next().is_some() {
                    return Err(AudioError::AmbiguousDevice(name.clone()));
                }
                first
            }
        };
        let description = device.description().ok();
        let opened_name = description.as_ref().map(|d| d.name());
        let default_route = matches!(selection, OutputSelection::Default)
            .then(|| DefaultRouteIdentity::new(device.id().ok(), opened_name));
        let device_name = opened_name.unwrap_or("未知设备").to_owned();
        let supported = device.default_output_config()?;
        let sample_rate = supported.sample_rate();
        let channels = supported.channels();
        let frame_channels = usize::from(channels).max(1);
        let capacity_frames = (sample_rate as usize * 2).clamp(2048, 192_000);
        let shared = Arc::new(Shared {
            control: Mutex::new(()),
            channels: frame_channels,
            samples: FrameRing::new(frame_channels, capacity_frames),
            active_job: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            played_generation: AtomicU64::new(0),
            volume_bits: AtomicU32::new(master_volume.clamp(0.0, 2.0).to_bits()),
            disconnected: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            played_samples: AtomicU64::new(0),
            pushed_samples: AtomicU64::new(0),
        });
        let writer = AudioWriter {
            shared: shared.clone(),
            sample_rate,
            channels,
        };
        let config: cpal::StreamConfig = supported.into();
        let error_shared = shared.clone();
        let error = move |_error: cpal::Error| {
            // A CPAL stream callback reports a broken output path. Some
            // backends use BackendSpecific instead of DeviceNotAvailable, so
            // every stream error must release a backpressured producer.
            error_shared.disconnected.store(true, Ordering::Release);
        };
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => {
                let callback_shared = shared.clone();
                device.build_output_stream(
                    config,
                    move |data: &mut [f32], _| {
                        fill(data, &callback_shared, |sample| sample);
                    },
                    error,
                    None,
                )?
            }
            cpal::SampleFormat::I16 => {
                let callback_shared = shared.clone();
                device.build_output_stream(
                    config,
                    move |data: &mut [i16], _| {
                        fill(data, &callback_shared, |sample| {
                            (sample * 32767.0).round() as i16
                        });
                    },
                    error,
                    None,
                )?
            }
            cpal::SampleFormat::U16 => {
                let callback_shared = shared.clone();
                device.build_output_stream(
                    config,
                    move |data: &mut [u16], _| {
                        fill(data, &callback_shared, |sample| {
                            ((sample + 1.0) * 32767.5).round() as u16
                        });
                    },
                    error,
                    None,
                )?
            }
            format => return Err(AudioError::UnsupportedSampleFormat(format)),
        };
        stream.play()?;
        Ok(Self {
            _stream: stream,
            writer,
            device_name,
            default_route,
        })
    }
}

struct DefaultRouteIdentity {
    id: OnceLock<cpal::DeviceId>,
    name: OnceLock<String>,
}

impl DefaultRouteIdentity {
    fn new(id: Option<cpal::DeviceId>, name: Option<&str>) -> Self {
        Self {
            id: id.map(OnceLock::from).unwrap_or_default(),
            name: name
                .map(|n| OnceLock::from(n.to_owned()))
                .unwrap_or_default(),
        }
    }

    fn changed(
        &self,
        current_id: Option<cpal::DeviceId>,
        description: impl FnOnce() -> Option<cpal::DeviceDescription>,
    ) -> bool {
        if let (Some(opened), Some(current)) = (self.id.get(), current_id.as_ref()) {
            return opened != current;
        }
        // IDs were inconclusive. Never compare a driver's actual name with the
        // UI's "unknown device" label. Learn the first reliable name instead.
        if let Some(d) = description() {
            if self.name.get_or_init(|| d.name().to_owned()) != d.name() {
                return true;
            }
        } else if self.name.get().is_some() {
            // Don't attach an unverified ID to a known name: a later probe
            // could identify this as a genuinely different default output.
            return false;
        }
        // A recovered ID is stronger evidence than a shared friendly name.
        // Save it only after the name check above; a previously set ID wins.
        current_id.is_some_and(|current| {
            self.id
                .set(current)
                .is_err_and(|current| self.id.get() != Some(&current))
        })
    }
}

fn can_render(shared: &Shared) -> bool {
    shared.active_job.load(Ordering::Acquire) != 0 && !shared.disconnected.load(Ordering::Acquire)
}

fn fill<T: Copy>(data: &mut [T], shared: &Shared, convert: impl Fn(f32) -> T) {
    if !can_render(shared) {
        // A revoked job or failed stream can have seconds of stale frames.
        // Don't drain them on the callback thread. The next activation or
        // dropping the old stream owns cleanup.
        if !data.is_empty() {
            data.fill(convert(0.0));
        }
        return;
    }
    match &shared.samples {
        FrameRing::Compact(q) => fill_from(data, shared, q, convert),
        FrameRing::Wide(q) => fill_from(data, shared, q, convert),
    }
}

fn fill_from<T: Copy, const N: usize>(
    data: &mut [T],
    shared: &Shared,
    queue: &ArrayQueue<TaggedFrame<N>>,
    convert: impl Fn(f32) -> T,
) {
    let volume = f32::from_bits(shared.volume_bits.load(Ordering::Relaxed));
    let channels = shared.channels;
    let mut played = 0u64;
    let mut played_generation = 0;
    let mut offset = 0usize;
    while offset < data.len() {
        let end = (offset + channels).min(data.len());
        let frame = loop {
            match queue.pop() {
                Some(tagged) => {
                    // The owner is cleared *before* the generation rotates.
                    // Checking the tag alone could keep playing revoked frames
                    // if the control thread is paused between those stores.
                    if !can_render(shared) {
                        break None;
                    }
                    if tagged.generation == shared.generation.load(Ordering::Acquire) {
                        break Some(tagged);
                    }
                }
                None => {
                    if can_render(shared) {
                        shared.underruns.fetch_add(1, Ordering::Relaxed);
                    }
                    break None;
                }
            }
        };
        let Some(frame) = frame else {
            // The producer may refill during this callback. Consume it on the
            // next callback rather than repeatedly probing an empty queue on
            // the real-time thread (including all idle callbacks).
            data[offset..].fill(convert(0.0));
            break;
        };
        if frame.generation != played_generation {
            // More than one activation may contribute to this callback buffer.
            // Only the newest one's position is still observable.
            played_generation = frame.generation;
            played = 0;
        }
        let frame_len = end - offset;
        for (channel, slot) in data[offset..end].iter_mut().enumerate() {
            let value = if channel < N {
                frame.values[channel]
            } else {
                0.0
            };
            *slot = convert((value * volume).clamp(-1.0, 1.0));
        }
        played += frame_len as u64;
        offset = end;
    }
    if played > 0 {
        if shared.played_generation.load(Ordering::Relaxed) == played_generation {
            shared.played_samples.fetch_add(played, Ordering::Release);
        } else {
            shared.played_samples.store(played, Ordering::Release);
            shared
                .played_generation
                .store(played_generation, Ordering::Release);
        }
    }
}

#[cfg(any(test, feature = "qa-fixtures"))]
pub(crate) fn test_writer(sample_rate: u32, channels: u16, capacity: usize) -> AudioWriter {
    let frame_channels = usize::from(channels).max(1);
    let capacity_frames = capacity.div_ceil(frame_channels).max(1);
    AudioWriter {
        shared: Arc::new(Shared {
            control: Mutex::new(()),
            channels: frame_channels,
            samples: FrameRing::new(frame_channels, capacity_frames),
            active_job: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            played_generation: AtomicU64::new(0),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            disconnected: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            played_samples: AtomicU64::new(0),
            pushed_samples: AtomicU64::new(0),
        }),
        sample_rate,
        channels,
    }
}

#[cfg(feature = "qa-fixtures")]
impl AudioWriter {
    /// Bounded mono output for end-to-end native audition fixtures.
    pub fn memory_fixture(sample_rate: u32, capacity: usize) -> Self {
        test_writer(sample_rate, 1, capacity)
    }

    /// Run the same fill routine into caller-owned memory, without CPAL.
    pub fn fill_fixture_output(&self, target: &mut [f32]) {
        fill(target, &self.shared, |sample| sample);
    }
}

#[cfg(test)]
#[tokio::test]
async fn caption_progress_tracks_only_the_active_writer_job() {
    let writer = test_writer(1000, 1, 128);
    let reader = writer.progress_reader();
    writer.activate(17);
    assert_eq!(reader.fraction_for(17), None);
    writer
        .push_interleaved(17, &[0.25; 90], &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reader.fraction_for(17), Some(0.0));
    assert_eq!(writer.render_test_frames(30), vec![0.25; 30]);
    assert_eq!(reader.fraction_for(18), None);
    assert_eq!(reader.fraction_for(17), Some(1.0 / 3.0));
    assert_eq!(writer.render_test_frames(30), vec![0.25; 30]);
    assert_eq!(reader.fraction_for(17), Some(2.0 / 3.0));
    assert_eq!(writer.render_test_frames(30), vec![0.25; 30]);
    assert_eq!(reader.fraction_for(17), Some(1.0));
    writer.activate(18);
    assert_eq!(reader.fraction_for(17), None);
    assert_eq!(reader.fraction_for(18), None);
    writer
        .push_interleaved(18, &[0.25; 30], &CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(reader.fraction_for(18), Some(0.0));
    writer.cancel_active();
    assert_eq!(reader.fraction_for(18), None);
    assert_eq!(reader.fraction_for(17), None);
    drop(writer);
    assert_eq!(reader.fraction_for(17), None);
}

#[cfg(test)]
impl AudioWriter {
    pub(crate) fn disconnect_test_device(&self) {
        self.shared.disconnected.store(true, Ordering::Release);
    }

    pub(crate) fn take_test_samples(&self) -> Vec<f32> {
        let mut result = Vec::new();
        let channels = self.shared.channels.min(MAX_FRAME_CHANNELS);
        fn take<const N: usize>(
            queue: &ArrayQueue<TaggedFrame<N>>,
            out: &mut Vec<f32>,
            channels: usize,
        ) {
            while let Some(frame) = queue.pop() {
                out.extend_from_slice(&frame.values[..channels.min(N)]);
            }
        }
        match &self.shared.samples {
            FrameRing::Compact(q) => take(q, &mut result, channels),
            FrameRing::Wide(q) => take(q, &mut result, channels),
        }
        result
    }

    pub(crate) fn render_test_frames(&self, samples: usize) -> Vec<f32> {
        let mut output = vec![0.0; samples];
        fill(&mut output, &self.shared, |sample| sample);
        output
    }
}

#[cfg(test)]
mod callback_regression;

#[cfg(test)]
mod tests {
    use super::*;

    fn test_frame(generation: u64, samples: &[f32]) -> TaggedFrame {
        let mut values = [0.0f32; MAX_FRAME_CHANNELS];
        for (slot, value) in values.iter_mut().zip(samples.iter()) {
            *slot = *value;
        }
        TaggedFrame { generation, values }
    }

    #[tokio::test]
    async fn compact_and_wide_rings_preserve_complete_frames_progress_and_reset() {
        assert!(size_of::<TaggedFrame<2>>() < size_of::<TaggedFrame<MAX_FRAME_CHANNELS>>());
        for channels in [1u16, 2, 3, 6, 8, 16] {
            let count = usize::from(channels);
            let writer = test_writer(1_000, channels, count * 3);
            assert_eq!(
                matches!(writer.shared.samples, FrameRing::Compact(_)),
                channels <= 2
            );
            let cancel = CancellationToken::new();
            let frame: Vec<_> = (1..=count).map(|i| i as f32 / 32.0).collect();
            let second: Vec<_> = frame.iter().map(|v| -*v).collect();
            let marked = AtomicBool::new(false);
            writer.activate(1);
            writer
                .push_interleaved_marked(1, &frame, &cancel, &marked)
                .await
                .unwrap();
            assert!(marked.load(Ordering::Acquire));
            assert_eq!(writer.queued_samples(), count);
            writer.activate(2); // old complete frame discarded, queue allocation reused
            assert_eq!(writer.queued_samples(), 0);
            assert_eq!(writer.progress().job_id, 2);
            assert_eq!(writer.progress().played_ms, 0);
            writer.push_interleaved(2, &second, &cancel).await.unwrap();
            writer.deactivate_if(1); // late old job must not stop the new job
            assert_eq!(writer.render_test_frames(count), second);
            assert_eq!(writer.progress().played_ms, 1);
            assert_eq!(writer.render_test_frames(count), vec![0.0; count]);
            writer.push_interleaved(2, &frame, &cancel).await.unwrap();
            writer.cancel_active();
            assert_eq!(writer.render_test_frames(count), vec![0.0; count]);
            let shared = Arc::downgrade(&writer.shared);
            drop(writer);
            assert!(
                shared.upgrade().is_none(),
                "device queue outlived its only owner"
            );
        }
    }

    #[tokio::test]
    async fn global_stop_revokes_full_ring_without_popping_frames_under_control_lock() {
        const FRAMES: usize = 96_000;
        let writer = test_writer(48_000, 2, FRAMES * 2);
        let token = CancellationToken::new();
        writer.activate_for(14, &token).unwrap();
        writer
            .push_interleaved(14, &vec![0.625; FRAMES * 2], &token)
            .await
            .unwrap();
        assert_eq!(writer.shared.samples.len(), FRAMES);
        let pending = writer.push_interleaved(14, &[-0.5, 0.5], &token);
        tokio::pin!(pending);
        assert!(futures_util::poll!(&mut pending).is_pending());

        // The public global Stop, not the scheduler's per-job deactivate.
        writer.cancel_active();
        assert_eq!(
            writer.shared.samples.len(),
            FRAMES,
            "Stop must perform zero ring pops"
        );
        assert_eq!(writer.render_test_frames(4), [0.0; 4]);
        assert_eq!(writer.shared.samples.len(), FRAMES);
        assert_eq!(writer.queued_samples(), 0);
        assert_eq!(writer.progress(), OutputProgress::default());
        assert!(matches!(pending.await, Err(AudioError::Cancelled)));
        writer.cancel_active();
        assert_eq!(writer.shared.samples.len(), FRAMES);

        writer.activate_for(14, &token).unwrap(); // New scheduler may reuse the public ID.
        assert_eq!(writer.shared.samples.len(), 0);
        writer
            .push_interleaved(14, &[-0.75, 0.75], &token)
            .await
            .unwrap();
        assert_eq!(writer.render_test_frames(4), [-0.75, 0.75, 0.0, 0.0]);
    }

    #[tokio::test]
    async fn revoked_backlog_is_not_drained_by_a_tiny_realtime_callback() {
        // One second of queued two-channel PCM, then a one-frame device request.
        // Non-realtime activation owns cleanup. The callback must not do O(backlog)
        // pops merely to produce silence, including a revocation mid-callback.
        const FRAMES: usize = 48_000;
        for during_callback in [false, true] {
            let writer = test_writer(48_000, 2, FRAMES * 2);
            let token = CancellationToken::new();
            writer.activate(11);
            writer
                .push_interleaved(11, &vec![0.5; FRAMES * 2], &token)
                .await
                .unwrap();
            if during_callback {
                let revoked = std::cell::Cell::new(false);
                let mut data = [1.0; 4];
                fill(&mut data, &writer.shared, |sample| {
                    if !revoked.replace(true) {
                        writer.deactivate_if(11);
                    }
                    sample
                });
                assert_eq!(data, [0.5, 0.5, 0.0, 0.0]);
                assert!(writer.shared.samples.len() >= FRAMES - 2);
            } else {
                writer.deactivate_if(11);
                assert_eq!(writer.render_test_frames(2), [0.0, 0.0]);
                assert_eq!(writer.shared.samples.len(), FRAMES);
            }
            assert_eq!(writer.underruns(), 0);
            assert_eq!(
                writer.queued_samples(),
                0,
                "revoked frames are not playable"
            );
            assert_eq!(writer.progress(), OutputProgress::default());
            writer.activate(12);
            assert_eq!(writer.queued_samples(), 0);
            writer
                .push_interleaved(12, &[0.25, -0.625], &token)
                .await
                .unwrap();
            assert_eq!(writer.render_test_frames(2), [0.25, -0.625]);
        }
    }

    #[tokio::test]
    async fn callback_honors_revocation_before_the_generation_increment() {
        let writer = test_writer(1000, 2, 12);
        let token = CancellationToken::new();
        writer.activate_for(37, &token).unwrap();
        writer
            .push_interleaved(37, &[0.25, -0.25, 0.5, -0.5, 0.75, -0.75], &token)
            .await
            .unwrap();
        let paused = std::cell::Cell::new(false);
        let mut data = [1.0; 6];
        fill(&mut data, &writer.shared, |sample| {
            if !paused.replace(true) {
                // Reproduce a control thread paused immediately after the CAS
                // in deactivate_if. The first frame was already selected.
                writer
                    .shared
                    .active_job
                    .compare_exchange(37, 0, Ordering::AcqRel, Ordering::Acquire)
                    .unwrap();
            }
            sample
        });
        assert_eq!(data, [0.25, -0.25, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(writer.underruns(), 0);
        assert_eq!(writer.progress(), OutputProgress::default());
        writer.shared.generation.fetch_add(1, Ordering::AcqRel);
        writer.activate_for(37, &token).unwrap();
        writer
            .push_interleaved(37, &[-0.625, 0.625], &token)
            .await
            .unwrap();
        assert_eq!(writer.render_test_frames(2), [-0.625, 0.625]);
        assert_eq!(
            writer.progress(),
            OutputProgress {
                job_id: 37,
                played_ms: 1,
                queued_ms: 0
            }
        );
    }

    #[test]
    fn underruns_exclude_idle_and_cancelled_silence() {
        let writer = test_writer(48_000, 2, 16);
        for _ in 0..8 {
            assert_eq!(writer.render_test_frames(16), [0.0; 16]);
        }
        assert_eq!(writer.underruns(), 0, "no job requested any audio");

        writer.activate(1);
        assert_eq!(writer.render_test_frames(16), [0.0; 16]);
        assert_eq!(writer.underruns(), 1, "active job callback ran short");

        writer.deactivate_if(1);
        assert_eq!(writer.render_test_frames(16), [0.0; 16]);
        assert_eq!(writer.underruns(), 1, "stopped output is expected silence");
    }

    #[test]
    fn empty_callback_fills_all_formats_and_preserves_later_pcm() {
        let writer = test_writer(48_000, 2, 16);
        writer.activate(1);
        let mut signed = [123i16; 16];
        fill(&mut signed, &writer.shared, |sample| {
            (sample * i16::MAX as f32) as i16
        });
        assert_eq!(signed, [0; 16]);
        let mut unsigned = [0u16; 16];
        fill(&mut unsigned, &writer.shared, |sample| {
            ((sample + 1.0) * 0.5 * u16::MAX as f32) as u16
        });
        assert_eq!(unsigned, [32767; 16]);
        writer
            .shared
            .samples
            .push(test_frame(99, &[0.9, -0.9]))
            .unwrap_or_else(|_| panic!("test queue unexpectedly full"));
        writer
            .shared
            .samples
            .push(test_frame(1, &[0.5, -0.5]))
            .unwrap_or_else(|_| panic!("test queue unexpectedly full"));
        let mut values = [9.0; 16];
        fill(&mut values, &writer.shared, |sample| sample);
        assert_eq!(values[..2], [0.5, -0.5]);
        assert_eq!(values[2..], [0.0; 14]);
        assert_eq!(writer.shared.played_samples.load(Ordering::Relaxed), 2);
        assert_eq!(writer.shared.underruns.load(Ordering::Relaxed), 3);
        writer
            .shared
            .samples
            .push(test_frame(1, &[0.25, -0.25]))
            .unwrap_or_else(|_| panic!("test queue unexpectedly full"));
        assert_eq!(writer.render_test_frames(2), vec![0.25, -0.25]);
    }

    #[tokio::test]
    async fn progress_counts_only_heard_samples_of_the_active_job() {
        let writer = test_writer(1_000, 1, 4_000);
        let cancel = CancellationToken::new();
        assert_eq!(writer.progress(), OutputProgress::default());
        writer.activate(7);
        writer
            .push_interleaved(7, &[0.1; 1_500], &cancel)
            .await
            .unwrap();
        assert_eq!(
            writer.progress(),
            OutputProgress {
                job_id: 7,
                played_ms: 0,
                queued_ms: 1_500
            }
        );
        writer.render_test_frames(500);
        assert_eq!(
            writer.progress(),
            OutputProgress {
                job_id: 7,
                played_ms: 500,
                queued_ms: 1_000
            }
        );
        // A new job starts from zero; stale samples of job 7 are discarded.
        writer.activate(8);
        writer.render_test_frames(200);
        assert_eq!(
            writer.progress(),
            OutputProgress {
                job_id: 8,
                played_ms: 0,
                queued_ms: 0
            }
        );
        writer.deactivate_if(8);
        assert_eq!(writer.progress(), OutputProgress::default());
    }

    #[tokio::test]
    async fn cancelled_job_cannot_reactivate_or_erase_next_jobs_pcm() {
        let writer = test_writer(48_000, 1, 8);
        let old_cancel = CancellationToken::new();
        writer.activate_for(7, &old_cancel).unwrap();
        // The old task is already past readiness and is descheduled before
        // activation. Skip invalidates it; the next job queues valid audio.
        old_cancel.cancel();
        writer.deactivate_if(7);
        let next_cancel = CancellationToken::new();
        writer.activate_for(8, &next_cancel).unwrap();
        writer
            .push_interleaved(8, &[0.25], &next_cancel)
            .await
            .unwrap();
        let late = writer.activate_for(7, &old_cancel);
        assert_eq!(
            writer.render_test_frames(1),
            [0.25],
            "late old activation erased current PCM"
        );
        assert!(matches!(late, Err(AudioError::Cancelled)));
        assert_eq!(writer.shared.active_job.load(Ordering::Acquire), 8);
    }

    #[test]
    fn disconnected_device_refuses_to_activate_a_job() {
        let writer = test_writer(48_000, 1, 8);
        writer.disconnect_test_device();
        assert!(matches!(
            writer.activate_for(5, &CancellationToken::new()),
            Err(AudioError::Disconnected)
        ));
        assert_eq!(writer.shared.active_job.load(Ordering::Acquire), 0);
    }

    #[tokio::test]
    async fn disconnected_output_cannot_render_queued_frames_on_a_late_callback() {
        let writer = test_writer(48_000, 2, 96_000);
        let token = CancellationToken::new();
        writer.activate_for(71, &token).unwrap();
        writer
            .push_interleaved(71, &[0.25, -0.25, 0.625, -0.625], &token)
            .await
            .unwrap();
        assert_eq!(writer.queued_samples(), 4);
        writer.disconnect_test_device();
        assert_eq!(writer.render_test_frames(4), [0.0; 4]);
        let mut unsigned = [0u16; 4];
        fill(&mut unsigned, &writer.shared, |sample| {
            ((sample + 1.) * 32767.5).round() as u16
        });
        assert_eq!(
            unsigned, [32_768; 4],
            "silence uses the device's sample format"
        );
        assert_eq!(writer.queued_samples(), 0, "stale samples are not playable");
        assert_eq!(
            writer.shared.samples.len(),
            2,
            "callback must not drain stale audio"
        );
        assert_eq!(
            writer.progress().job_id,
            0,
            "no progress on the abandoned route"
        );
        assert_eq!(writer.underruns(), 0);
        assert!(matches!(
            writer.wait_until_drained(71, &token).await,
            Err(AudioError::Disconnected)
        ));

        // A replacement stream owns separate state; the old latch and queue
        // must not mute an audition even if its scheduler reuses the job ID.
        let replacement = test_writer(48_000, 2, 96_000);
        replacement.activate_for(71, &token).unwrap();
        replacement
            .push_interleaved(71, &[-0.75, 0.75], &token)
            .await
            .unwrap();
        assert_eq!(replacement.render_test_frames(2), [-0.75, 0.75]);
        assert_eq!(writer.render_test_frames(2), [0.0; 2]);
    }

    #[tokio::test]
    async fn disconnect_during_callback_stops_before_the_next_frame() {
        let writer = test_writer(48_000, 2, 96_000);
        let token = CancellationToken::new();
        writer.activate_for(71, &token).unwrap();
        writer
            .push_interleaved(71, &[0.25, -0.25, 0.625, -0.625], &token)
            .await
            .unwrap();
        let mut output = [f32::NAN; 6];
        fill(&mut output, &writer.shared, |sample| {
            if sample == 0.25 {
                writer.disconnect_test_device();
            }
            sample
        });
        assert_eq!(output, [0.25, -0.25, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(writer.shared.played_samples.load(Ordering::Acquire), 2);
        assert_eq!(writer.underruns(), 0);
    }

    #[test]
    fn default_device_change_prefers_identity_and_degrades_to_name() {
        let route = DefaultRouteIdentity::new(Some(test_endpoint("first")), Some("Output"));
        let name_probes = std::cell::Cell::new(0);
        let probe = |name: Option<&str>| {
            name_probes.set(name_probes.get() + 1);
            name.map(test_description)
        };
        for _ in 0..720 {
            assert!(!route.changed(Some(test_endpoint("first")), || probe(Some("Renamed"))));
        }
        assert!(route.changed(Some(test_endpoint("second")), || probe(Some("Output"))));
        assert_eq!(name_probes.get(), 0, "known IDs skip WASAPI property reads");
        let no_id = DefaultRouteIdentity::new(None, Some("Output"));
        assert!(!no_id.changed(Some(test_endpoint("first")), || probe(Some("Output"))));
        assert!(route.changed(None, || probe(Some("Another"))));
        assert!(!route.changed(None, || probe(None)));
        assert_eq!(
            name_probes.get(),
            3,
            "each missing-ID poll probes the name once"
        );
    }

    fn test_endpoint(id: &str) -> cpal::DeviceId {
        cpal::DeviceId::new(cpal::ALL_HOSTS[0], id)
    }

    fn test_description(name: &str) -> cpal::DeviceDescription {
        cpal::DeviceDescriptionBuilder::new(name).build()
    }

    #[test]
    fn recovered_metadata_is_not_itself_a_device_switch() {
        let route = DefaultRouteIdentity::new(None, None);
        assert!(!route.changed(None, || None));
        assert!(!route.changed(None, || Some(test_description("Speakers"))));
        assert!(!route.changed(None, || None));
        assert!(route.changed(None, || Some(test_description("Headset"))));
    }

    #[test]
    fn id_alone_can_establish_a_completely_unknown_route() {
        let route = DefaultRouteIdentity::new(None, None);
        assert!(!route.changed(Some(test_endpoint("first")), || None));
        assert!(!route.changed(Some(test_endpoint("first")), || panic!(
            "ID is authoritative"
        )));
        assert!(route.changed(Some(test_endpoint("other")), || panic!(
            "ID is authoritative"
        )));
    }

    #[test]
    fn recovered_id_detects_a_different_device_with_the_same_name() {
        let route = DefaultRouteIdentity::new(None, Some("Speakers"));
        // A new ID must not be associated with a known route without a name match.
        assert!(!route.changed(Some(test_endpoint("other")), || None));
        assert!(
            route.changed(Some(test_endpoint("other")), || Some(test_description(
                "Headset"
            )))
        );
        assert!(
            !route.changed(Some(test_endpoint("first")), || Some(test_description(
                "Speakers"
            )))
        );
        assert!(
            route.changed(Some(test_endpoint("other")), || Some(test_description(
                "Speakers"
            )))
        );
    }

    #[tokio::test]
    async fn fixed_buffer_cancellation_and_volume() {
        let shared = Arc::new(Shared {
            control: Mutex::new(()),
            channels: 1,
            samples: FrameRing::new(1, 2),
            active_job: AtomicU64::new(0),
            generation: AtomicU64::new(0),
            played_generation: AtomicU64::new(0),
            volume_bits: AtomicU32::new(1.0f32.to_bits()),
            disconnected: AtomicBool::new(false),
            underruns: AtomicU64::new(0),
            played_samples: AtomicU64::new(0),
            pushed_samples: AtomicU64::new(0),
        });
        let writer = AudioWriter {
            shared,
            sample_rate: 48_000,
            channels: 1,
        };
        writer.activate(7);
        writer.set_master_volume(0.5);
        let token = CancellationToken::new();
        writer
            .push_interleaved(7, &[0.8, -0.8], &token)
            .await
            .unwrap();
        let mut output = [0f32; 2];
        fill(&mut output, &writer.shared, |sample| sample);
        assert_eq!(output, [0.4, -0.4]);
        writer.cancel_active();
        assert!(matches!(
            writer.push_interleaved(7, &[1.0], &token).await,
            Err(AudioError::Cancelled)
        ));
        writer.activate(8);
        writer.push_interleaved(8, &[0.25], &token).await.unwrap();
        writer.deactivate_if(7);
        assert_eq!(writer.shared.active_job.load(Ordering::Acquire), 8);
        let mut next = [0f32; 1];
        fill(&mut next, &writer.shared, |sample| sample);
        assert_eq!(next, [0.125]);
    }

    #[tokio::test]
    async fn empty_queue_still_reports_cancel_or_disconnected_device() {
        let writer = test_writer(48_000, 2, 8);
        writer.activate(42);
        let cancelled = CancellationToken::new();
        cancelled.cancel();
        assert!(matches!(
            writer.wait_until_drained(42, &cancelled).await,
            Err(AudioError::Cancelled)
        ));

        let active = CancellationToken::new();
        writer.shared.disconnected.store(true, Ordering::Release);
        assert!(matches!(
            writer.wait_until_drained(42, &active).await,
            Err(AudioError::Disconnected)
        ));

        writer.shared.disconnected.store(false, Ordering::Release);
        writer.deactivate_if(42);
        assert!(matches!(
            writer.wait_until_drained(42, &active).await,
            Err(AudioError::Cancelled)
        ));
    }

    #[tokio::test]
    async fn stopped_callback_releases_backpressured_producer() {
        let writer = test_writer(48_000, 1, 2);
        writer.activate(91);
        let cancel = CancellationToken::new();
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            writer.push_interleaved_with_stall_timeout(
                91,
                &[0.25, 0.5, 0.75],
                &cancel,
                Duration::from_millis(30),
            ),
        )
        .await
        .expect("stalled writer did not finish");
        assert!(matches!(result, Err(AudioError::Stalled)));
        assert!(writer.disconnected());
    }

    #[tokio::test]
    async fn stopped_callback_releases_drain_waiter() {
        let writer = test_writer(48_000, 1, 2);
        writer.activate(92);
        let cancel = CancellationToken::new();
        writer.push_interleaved(92, &[0.25], &cancel).await.unwrap();
        let result = tokio::time::timeout(
            Duration::from_secs(1),
            writer.wait_until_drained_with_stall_timeout(92, &cancel, Duration::from_millis(30)),
        )
        .await
        .expect("stalled drain did not finish");
        assert!(matches!(result, Err(AudioError::Stalled)));
        assert!(writer.disconnected());
    }

    #[tokio::test]
    async fn stereo_frames_never_misalign_after_underrun() {
        let writer = test_writer(48_000, 2, 8);
        writer.activate(95);
        let cancel = CancellationToken::new();
        writer
            .push_interleaved(95, &[0.25, -0.25], &cancel)
            .await
            .unwrap();
        // Callback buffer larger than queued audio causes an underrun; the next
        // pushed stereo frame must still land on [L, R] = [0, 1].
        let first = writer.render_test_frames(4);
        assert_eq!(first, vec![0.25, -0.25, 0.0, 0.0]);
        writer
            .push_interleaved(95, &[0.75, -0.75], &cancel)
            .await
            .unwrap();
        let second = writer.render_test_frames(2);
        assert_eq!(second, vec![0.75, -0.75]);
    }
}
