//! Incremental FFmpeg decode/resample/atempo process feeding the CPAL buffer.
//! The caller supplies an explicit executable path shipped with the app.

use crate::audio::{AudioError, AudioWriter};
use crate::tts::{AudioEncoding, AudioStream};
use crate::wav::{WavError, WavPcmParser};
#[cfg(windows)]
use decoder_child::Child;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::AtomicBool;
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
#[cfg(not(windows))]
use tokio::process::Child;
use tokio::process::Command;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Error)]
pub enum DecodeError {
    #[error("找不到音频组件 ffmpeg.exe")]
    MissingFfmpeg,
    #[error("找不到音效文件")]
    MissingSound,
    #[error("音频播放已取消")]
    Cancelled,
    #[error("音频组件无法启动：{0}")]
    Start(#[source] io::Error),
    #[error("音频输入或输出中断：{0}")]
    Pipe(#[source] io::Error),
    #[error("语音服务失败：{0}")]
    Tts(String),
    #[error("音频组件无法解码此音频，退出码：{0:?}")]
    InvalidAudio(Option<i32>),
    #[error("音频管道关闭，音频组件退出码：{0:?}")]
    ProcessExit(Option<i32>),
    #[error("音频格式未对齐或数据截断")]
    Misaligned,
    #[error("WAV 流无效：{0}")]
    Wav(#[from] WavError),
    #[error("音频输出失败：{0}")]
    Output(#[from] AudioError),
    #[error("不支持的语速，范围为 0.5 到 2.0")]
    InvalidSpeed,
    #[error("不支持的语音音量，范围为 0 到 2.0")]
    InvalidVolume,
}

pub struct TtsPlayback<'a> {
    pub speed: f32,
    pub voice_volume: f32,
    pub speech_progress: &'a AtomicBool,
}

fn ensure_ffmpeg(path: &Path) -> Result<(), DecodeError> {
    if path.is_file() {
        Ok(())
    } else {
        Err(DecodeError::MissingFfmpeg)
    }
}

fn output_args(command: &mut Command, output: &AudioWriter, speed: f32) -> Result<(), DecodeError> {
    if !speed.is_finite() || !(0.5..=2.0).contains(&speed) {
        return Err(DecodeError::InvalidSpeed);
    }
    command.args(["-vn", "-sn", "-dn"]);
    if (speed - 1.0).abs() > 0.0001 {
        command.args(["-af", &format!("atempo={speed:.4}")]);
    }
    command.args([
        "-ac",
        &output.channels.to_string(),
        "-ar",
        &output.sample_rate.to_string(),
        "-f",
        "f32le",
        "pipe:1",
    ]);
    Ok(())
}

fn base_command(path: &Path) -> Result<Command, DecodeError> {
    ensure_ffmpeg(path)?;
    let mut command = Command::new(path);
    #[cfg(windows)]
    hide_console(&mut command);
    command.args(["-hide_banner", "-nostdin", "-loglevel", "error"]);
    command.kill_on_drop(true);
    command.stderr(Stdio::null());
    command.stdout(Stdio::piped());
    Ok(command)
}

#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

    command.creation_flags(CREATE_NO_WINDOW);
}

fn spawn_decoder(command: &mut Command, stdin: bool) -> io::Result<Child> {
    #[cfg(windows)]
    {
        decoder_child::Child::spawn(command, stdin)
    }
    #[cfg(not(windows))]
    {
        let _ = stdin;
        command.spawn()
    }
}

#[cfg(windows)]
mod decoder_child {
    use super::*;
    use crate::owned_process::OwnedChild;
    use std::os::windows::io::OwnedHandle;
    pub(super) struct Child {
        native: OwnedChild,
        pub stdin: Option<tokio::process::ChildStdin>,
        pub stdout: Option<tokio::process::ChildStdout>,
    }
    impl Child {
        pub(super) fn spawn(command: &Command, stdin: bool) -> io::Result<Self> {
            let mut native = OwnedChild::spawn(command.as_std(), stdin, true, false)?;
            let stdin = native
                .stdin
                .take()
                .map(|file| tokio::process::ChildStdin::from_std(OwnedHandle::from(file).into()))
                .transpose()?;
            let stdout = native
                .stdout
                .take()
                .map(|file| tokio::process::ChildStdout::from_std(OwnedHandle::from(file).into()))
                .transpose()?;
            Ok(Self {
                native,
                stdin,
                stdout,
            })
        }
        pub(super) async fn wait(&mut self) -> io::Result<std::process::ExitStatus> {
            self.native.wait().await
        }
        pub(super) async fn kill(&mut self) -> io::Result<()> {
            self.native.kill().await
        }
    }
}

/// Decode a TTS response as it arrives. PCM from dots.tts receives a local
/// `atempo` filter, never a server-side speed value. The per-voice gain applies
/// only to this speech fragment; the CPAL master gain applies to all audio.
pub async fn play_tts(
    ffmpeg_path: &Path,
    mut stream: AudioStream,
    output: &AudioWriter,
    job_id: u64,
    playback: TtsPlayback<'_>,
    cancel: &CancellationToken,
) -> Result<(), DecodeError> {
    if !playback.voice_volume.is_finite() || !(0.0..=2.0).contains(&playback.voice_volume) {
        return Err(DecodeError::InvalidVolume);
    }
    let encoding = stream.encoding();
    let mut wav_parser = if encoding == AudioEncoding::Wav {
        Some(WavPcmParser::default())
    } else {
        None
    };
    let mut initial_pcm = Vec::new();
    if let Some(parser) = wav_parser.as_mut() {
        while parser.format().is_none() {
            let packet = tokio::select! {
                biased;
                _ = cancel.cancelled() => return Err(DecodeError::Cancelled),
                packet = stream.recv() => packet,
            };
            let packet = packet
                .ok_or(WavError::NoAudio)?
                .map_err(|error| DecodeError::Tts(error.to_string()))?;
            initial_pcm.extend(parser.feed(&packet)?);
        }
    }
    // Native PCM only handles exact rates and verified mono/stereo layouts.
    // Every other layout, rate or tempo stays in FFmpeg. Keep the
    // bundled-component integrity contract; this route simply does not spawn it.
    let pcm_format = match encoding {
        AudioEncoding::Wav => wav_parser.as_ref().and_then(WavPcmParser::format),
        AudioEncoding::PcmS16Le {
            sample_rate,
            channels,
        } => Some(crate::wav::PcmFormat {
            sample_rate,
            channels,
        }),
        AudioEncoding::AacAdts => None,
    };
    if playback.speed == 1.0
        && let Some(format) = pcm_format
        && matches!(format.channels, 1 | 2)
        && matches!(output.channels, 1 | 2)
        && format.sample_rate != 0
        && format.sample_rate == output.sample_rate
    {
        ensure_ffmpeg(ffmpeg_path)?;
        // For WAV the first packet was consumed to obtain its header and
        // may already contain audio. For raw PCM it is still in the stream.
        return play_matching_pcm16(
            stream,
            NativePcmInput {
                parser: wav_parser,
                pcm: initial_pcm,
                channels: format.channels,
            },
            output,
            job_id,
            playback,
            cancel,
        )
        .await;
    }
    let mut command = base_command(ffmpeg_path)?;
    match encoding {
        AudioEncoding::Wav => {
            let format = wav_parser
                .as_ref()
                .and_then(WavPcmParser::format)
                .expect("header parsed");
            command.args([
                "-f",
                "s16le",
                "-ar",
                &format.sample_rate.to_string(),
                "-ac",
                &format.channels.to_string(),
            ]);
        }
        AudioEncoding::AacAdts => {
            command.args(["-f", "aac"]);
        }
        AudioEncoding::PcmS16Le {
            sample_rate,
            channels,
        } => {
            if sample_rate == 0 || channels == 0 {
                return Err(DecodeError::Misaligned);
            }
            command.args([
                "-f",
                "s16le",
                "-ar",
                &sample_rate.to_string(),
                "-ac",
                &channels.to_string(),
            ]);
        }
    }
    if pcm_format.is_some() {
        // The WAV header has already been validated and stripped, or the
        // stream explicitly declares s16le. Rate and channel count are known.
        // Some decoders otherwise wait for more than half a second of PCM
        // before producing any output. Leave encoded AAC probing untouched.
        command.args(["-probesize", "32"]);
    }
    command.args(["-i", "pipe:0"]);
    output_args(&mut command, output, playback.speed)?;
    command.stdin(Stdio::piped());
    let mut child = spawn_decoder(&mut command, true).map_err(DecodeError::Start)?;
    let mut stdin = child.stdin.take().expect("piped ffmpeg stdin");
    let stdout = child.stdout.take().expect("piped ffmpeg stdout");
    let feeder = async move {
        if !initial_pcm.is_empty() {
            stdin
                .write_all(&initial_pcm)
                .await
                .map_err(DecodeError::Pipe)?;
        }
        while let Some(chunk) = stream.recv().await {
            let bytes = chunk.map_err(|error| DecodeError::Tts(error.to_string()))?;
            if let Some(parser) = wav_parser.as_mut() {
                let pcm = parser.feed(&bytes)?;
                if !pcm.is_empty() {
                    stdin.write_all(&pcm).await.map_err(DecodeError::Pipe)?;
                }
            } else {
                stdin.write_all(&bytes).await.map_err(DecodeError::Pipe)?;
            }
        }
        if let Some(parser) = &wav_parser {
            parser.finish()?;
        }
        stdin.shutdown().await.map_err(DecodeError::Pipe)
    };
    let reader = read_pcm(
        stdout,
        output,
        job_id,
        playback.voice_volume,
        cancel,
        playback.speech_progress,
    );
    let pipeline = async { tokio::try_join!(feeder, reader) };
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(DecodeError::Cancelled),
        result = pipeline => result.map(|_| ()),
    };
    finish_child(&mut child, result, cancel).await?;
    output.wait_until_drained(job_id, cancel).await?;
    Ok(())
}

struct NativePcmInput {
    parser: Option<WavPcmParser>,
    pcm: Vec<u8>,
    channels: u16,
}

/// Inputs are bounded by the transport, and new packets are not requested
/// until the existing bounded output ring accepts the current packet.
async fn play_matching_pcm16(
    mut stream: AudioStream,
    input: NativePcmInput,
    output: &AudioWriter,
    job_id: u64,
    playback: TtsPlayback<'_>,
    cancel: &CancellationToken,
) -> Result<(), DecodeError> {
    let NativePcmInput {
        mut parser,
        mut pcm,
        channels,
    } = input;
    let frame_bytes = usize::from(channels) * 2;
    let stereo_from_mono = channels == 1 && output.channels == 2;
    let mono_from_stereo = channels == 2 && output.channels == 1;
    let mut samples = Vec::new();
    loop {
        let complete = pcm.len() / frame_bytes * frame_bytes;
        if complete != 0 {
            samples.clear();
            // First normalize exactly as FFmpeg. Mono -> stereo distributes
            // center energy equally; voice gain follows mixing, not vice versa.
            let floats = pcm[..complete]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| f32::from(i16::from_le_bytes(*pair)) * (1.0 / 32768.0));
            if stereo_from_mono {
                samples.extend(floats.flat_map(|v| {
                    let gain = (v * std::f32::consts::FRAC_1_SQRT_2 * playback.voice_volume)
                        .clamp(-1.0, 1.0);
                    [gain, gain]
                }));
            } else if mono_from_stereo {
                // swresample mixes float channels independently at -3 dB, *not*
                // (L + R) / 2. Preserve the two f32 roundings, then apply voice
                // gain and clamp once (loud in-phase channels can exceed 1).
                samples.extend(pcm[..complete].as_chunks::<4>().0.iter().map(|frame| {
                    let left = f32::from(i16::from_le_bytes([frame[0], frame[1]])) / 32768.0;
                    let right = f32::from(i16::from_le_bytes([frame[2], frame[3]])) / 32768.0;
                    let mix = left * std::f32::consts::FRAC_1_SQRT_2
                        + right * std::f32::consts::FRAC_1_SQRT_2;
                    (mix * playback.voice_volume).clamp(-1.0, 1.0)
                }));
            } else {
                samples.extend(floats.map(|v| (v * playback.voice_volume).clamp(-1.0, 1.0)));
            }
            output
                .push_interleaved_marked(job_id, &samples, cancel, playback.speech_progress)
                .await?;
            pcm.drain(..complete);
        }
        let next = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(DecodeError::Cancelled),
            packet = stream.recv() => packet,
        };
        let Some(next) = next else { break };
        let bytes = next.map_err(|err| DecodeError::Tts(err.to_string()))?;
        let bytes = match &mut parser {
            Some(parser) => parser.feed(&bytes)?,
            None => bytes,
        };
        if pcm.is_empty() {
            pcm = bytes;
        } else {
            // At most one partial interleaved frame is carried.
            pcm.extend_from_slice(&bytes);
        }
    }
    if let Some(parser) = parser {
        parser.finish()?;
    }
    if !pcm.is_empty() {
        return Err(DecodeError::Misaligned);
    }
    output.wait_until_drained(job_id, cancel).await?;
    Ok(())
}

/// Play one managed sound asset using the same device and FIFO slot. No voice
/// speed or voice gain touches this path.
pub async fn play_sound(
    ffmpeg_path: &Path,
    sound_path: &Path,
    output: &AudioWriter,
    job_id: u64,
    cancel: &CancellationToken,
) -> Result<(), DecodeError> {
    play_sound_marked(
        ffmpeg_path,
        sound_path,
        output,
        job_id,
        cancel,
        &AtomicBool::new(false),
    )
    .await
}

pub(crate) async fn play_sound_marked(
    ffmpeg_path: &Path,
    sound_path: &Path,
    output: &AudioWriter,
    job_id: u64,
    cancel: &CancellationToken,
    pcm_progress: &AtomicBool,
) -> Result<(), DecodeError> {
    if !sound_path.is_file() {
        return Err(DecodeError::MissingSound);
    }
    let mut command = base_command(ffmpeg_path)?;
    command.arg("-i").arg(sound_path);
    output_args(&mut command, output, 1.0)?;
    command.stdin(Stdio::null());
    let mut child = spawn_decoder(&mut command, false).map_err(DecodeError::Start)?;
    let stdout = child.stdout.take().expect("piped ffmpeg stdout");
    let result = tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(DecodeError::Cancelled),
        result = read_pcm(stdout, output, job_id, 1.0, cancel, pcm_progress) => result,
    };
    finish_child(&mut child, result, cancel).await?;
    if !pcm_progress.load(std::sync::atomic::Ordering::Acquire) {
        return Err(DecodeError::InvalidAudio(None));
    }
    output.wait_until_drained(job_id, cancel).await?;
    Ok(())
}

async fn finish_child(
    child: &mut Child,
    result: Result<(), DecodeError>,
    cancel: &CancellationToken,
) -> Result<(), DecodeError> {
    if let Err(error) = result {
        // A broken stdin pipe often means the decoder has already crashed.
        // Preserve its exit code instead of replacing it with a pipe error.
        if matches!(error, DecodeError::Pipe(_)) {
            let status = tokio::select! {
                biased;
                _ = cancel.cancelled() => None,
                result = tokio::time::timeout(std::time::Duration::from_millis(250), child.wait()) => result.ok().and_then(Result::ok),
            };
            if let Some(status) = status
                && !status.success()
            {
                return Err(DecodeError::ProcessExit(status.code()));
            }
        }
        let _ = child.kill().await;
        return Err(error);
    }
    let status = tokio::select! {
        biased;
        _ = cancel.cancelled() => { let _ = child.kill().await; return Err(DecodeError::Cancelled); },
        status = child.wait() => status.map_err(DecodeError::Pipe)?,
    };
    if !status.success() {
        return Err(DecodeError::InvalidAudio(status.code()));
    }
    Ok(())
}

async fn read_pcm<R: AsyncRead + Unpin>(
    mut reader: R,
    output: &AudioWriter,
    job_id: u64,
    voice_volume: f32,
    cancel: &CancellationToken,
    pcm_progress: &AtomicBool,
) -> Result<(), DecodeError> {
    const BLOCK_BYTES: usize = 16 * 1024;
    let frame_bytes = usize::from(output.channels) * size_of::<f32>();
    if frame_bytes == 0 {
        return Err(DecodeError::Misaligned);
    }
    // Read the next pipe block immediately after the preceding partial
    // frame. The bulk PCM goes directly to conversion: only the incomplete
    // tail (at most one frame minus one byte) is ever moved.
    let mut input = vec![0; BLOCK_BYTES + frame_bytes - 1];
    let mut held = 0;
    let mut samples = Vec::with_capacity(input.len() / size_of::<f32>());
    loop {
        let count = tokio::select! {
            biased;
            _ = cancel.cancelled() => return Err(DecodeError::Cancelled),
            count = reader.read(&mut input[held..held + BLOCK_BYTES]) => count.map_err(DecodeError::Pipe)?,
        };
        if count == 0 {
            break;
        }
        held += count;
        let complete = held / frame_bytes * frame_bytes;
        if complete == 0 {
            continue;
        }
        samples.clear();
        for bytes in input[..complete].as_chunks::<4>().0 {
            let sample = f32::from_le_bytes(*bytes);
            samples.push((sample * voice_volume).clamp(-1.0, 1.0));
        }
        output
            .push_interleaved_marked(job_id, &samples, cancel, pcm_progress)
            .await?;
        input.copy_within(complete..held, 0);
        held -= complete;
    }
    if held != 0 {
        return Err(DecodeError::Misaligned);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decoder_exit_probe_child() {
        if std::env::var_os("DANMAKUVOICE_DECODER_EXIT_PROBE").is_some() {
            std::process::exit(37);
        }
    }

    #[tokio::test]
    async fn broken_pipe_preserves_decoder_exit_code() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "ffmpeg::tests::decoder_exit_probe_child"])
            .env("DANMAKUVOICE_DECODER_EXIT_PROBE", "1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        hide_console(&mut command);
        let mut child = spawn_decoder(&mut command, false).unwrap();
        child.wait().await.unwrap();
        let result = finish_child(
            &mut child,
            Err(DecodeError::Pipe(io::Error::from(
                io::ErrorKind::BrokenPipe,
            ))),
            &CancellationToken::new(),
        )
        .await;
        assert!(matches!(result, Err(DecodeError::ProcessExit(Some(37)))));
    }

    use crate::audio::test_writer;
    use crate::tts::{send_bytes, spawn_stream};
    use tokio::sync::oneshot;
    use tokio::time::{Duration, sleep, timeout};

    #[cfg(windows)]
    #[test]
    fn windows_console_probe_child() {
        if std::env::var_os("DANMAKUVOICE_CONSOLE_PROBE_CHILD").is_none() {
            return;
        }
        use windows_sys::Win32::System::Console::GetConsoleWindow;

        // SAFETY: Read-only query for the current process's console window.
        assert!(unsafe { GetConsoleWindow() }.is_null());
        println!("pipe-ok");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn windows_hidden_child_keeps_stdout_pipe() {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args([
            "--exact",
            "ffmpeg::tests::windows_console_probe_child",
            "--nocapture",
        ]);
        command.env("DANMAKUVOICE_CONSOLE_PROBE_CHILD", "1");
        command.stdin(Stdio::null());
        command.stdout(Stdio::piped());
        command.stderr(Stdio::piped());
        command.kill_on_drop(true);
        hide_console(&mut command);

        let mut child = spawn_decoder(&mut command, false).expect("child did not start");
        let mut output = String::new();
        timeout(
            Duration::from_secs(5),
            child.stdout.take().unwrap().read_to_string(&mut output),
        )
        .await
        .unwrap()
        .unwrap();
        assert!(
            timeout(Duration::from_secs(5), child.wait())
                .await
                .unwrap()
                .unwrap()
                .success()
        );
        assert!(output.contains("pipe-ok"));
    }

    struct FragmentedPcm<'a> {
        pending: &'a [u8],
        limits: &'a [usize],
        reads: usize,
    }

    impl AsyncRead for FragmentedPcm<'_> {
        fn poll_read(
            mut self: std::pin::Pin<&mut Self>,
            _cx: &mut std::task::Context<'_>,
            out: &mut tokio::io::ReadBuf<'_>,
        ) -> std::task::Poll<io::Result<()>> {
            let take = self.limits[self.reads % self.limits.len()]
                .min(self.pending.len())
                .min(out.remaining());
            let (chunk, tail) = self.pending.split_at(take);
            out.put_slice(chunk);
            self.pending = tail;
            self.reads += 1;
            std::task::Poll::Ready(Ok(()))
        }
    }

    #[tokio::test]
    async fn ffmpeg_pipe_reuses_frame_tail_without_reordering_or_padding_pcm() {
        let cancel = CancellationToken::new();
        let pattern = [
            0.125_f32,
            -0.0,
            1.1,
            -1.1,
            0.75,
            -0.25,
            f32::NAN,
            f32::INFINITY,
        ];
        for channels in [1, 2, 6, 16] {
            let n = usize::from(channels);
            let input: Vec<f32> = pattern.into_iter().cycle().take(5000 * n).collect();
            let mut bytes: Vec<u8> = input.iter().flat_map(|s| s.to_le_bytes()).collect();
            let full_len = bytes.len();
            bytes.extend([0x61; 3]); // an incomplete f32 at EOF
            let want: Vec<_> = input
                .into_iter()
                .map(|s| {
                    let v = (s * 1.25).clamp(-1.0, 1.0);
                    if v.is_finite() { v.to_bits() } else { 0 }
                })
                .collect();
            for limits in [&[16_384][..], &[1, 3, 2, 11, 63, 512, 8191, 16384][..]] {
                let writer = test_writer(48_000, channels, want.len());
                writer.activate(42);
                let marker = AtomicBool::new(false);
                for rejected_tail in [false, true] {
                    let reader = FragmentedPcm {
                        pending: if rejected_tail {
                            &bytes
                        } else {
                            &bytes[..full_len]
                        },
                        limits,
                        reads: 0,
                    };
                    let result = read_pcm(reader, &writer, 42, 1.25, &cancel, &marker).await;
                    if rejected_tail {
                        assert!(matches!(result, Err(DecodeError::Misaligned)));
                    } else {
                        result.unwrap();
                    }
                    assert!(marker.load(std::sync::atomic::Ordering::Acquire));
                    let actual: Vec<_> = writer
                        .take_test_samples()
                        .iter()
                        .map(|s| s.to_bits())
                        .collect();
                    assert_eq!(actual, want);
                }
            }
        }
    }

    async fn collect_synthetic_speech(
        executable: &Path,
        encoding: AudioEncoding,
        chunks: Vec<Vec<u8>>,
        rate: u32,
        channels: u16,
        gain: f32,
    ) -> (Result<(), DecodeError>, Vec<f32>, bool) {
        let token = CancellationToken::new();
        let writer = test_writer(rate, channels, 8_192);
        writer.activate(31);
        let progress = AtomicBool::new(false);
        let stream = spawn_stream(encoding, &token, move |sender, token| async move {
            for chunk in chunks {
                send_bytes(&sender, &token, &chunk).await;
            }
            Ok(())
        });
        let task = play_tts(
            executable,
            stream,
            &writer,
            31,
            TtsPlayback {
                speed: 1.0,
                voice_volume: gain,
                speech_progress: &progress,
            },
            &token,
        );
        tokio::pin!(task);
        let mut samples = Vec::new();
        let result = timeout(Duration::from_secs(8), async {
            loop {
                tokio::select! {
                    result = &mut task => break result,
                    _ = sleep(Duration::from_millis(1)) => samples.extend(writer.take_test_samples()),
                }
            }
        }).await.expect("synthetic speech got stuck");
        samples.extend(writer.take_test_samples());
        (
            result,
            samples,
            progress.load(std::sync::atomic::Ordering::Acquire),
        )
    }

    #[tokio::test]
    async fn matching_pcm_s16_and_wav_keep_frame_order_gain_and_fragment_boundaries_without_a_process()
     {
        // This is a regular file as required by component preflight but not
        // an executable. Any attempt to launch an external decoder fails.
        let not_executable = tempfile::NamedTempFile::new().unwrap();
        let source = [-32768_i16, 32767, -1, 0, 1, 16384, -16384, 1024];
        let raw: Vec<_> = source.iter().flat_map(|s| s.to_le_bytes()).collect();
        for (channels, output_channels) in [(1_u16, 1_u16), (1, 2), (2, 2)] {
            let mut wav = streaming_wav()[..44].to_vec();
            wav[22..24].copy_from_slice(&channels.to_le_bytes());
            wav[28..32].copy_from_slice(&(24_000 * u32::from(channels) * 2).to_le_bytes());
            wav[32..34].copy_from_slice(&(channels * 2).to_le_bytes());
            wav.extend_from_slice(&raw);
            for (encoding, bytes) in [
                (
                    AudioEncoding::PcmS16Le {
                        sample_rate: 24_000,
                        channels,
                    },
                    &raw,
                ),
                (AudioEncoding::Wav, &wav),
            ] {
                for boundary in [1, 3, 5, 47, 64] {
                    let chunks = bytes.chunks(boundary).map(<[u8]>::to_vec).collect();
                    let (result, actual, marked) = collect_synthetic_speech(
                        not_executable.path(),
                        encoding,
                        chunks,
                        24_000,
                        output_channels,
                        1.5,
                    )
                    .await;
                    result.unwrap();
                    assert!(marked);
                    let expected: Vec<_> = source
                        .iter()
                        .flat_map(|&s| {
                            let normalized = f32::from(s) / 32768.0;
                            let mixing = if channels == output_channels {
                                1.0
                            } else {
                                std::f32::consts::FRAC_1_SQRT_2
                            };
                            let v = (normalized * mixing * 1.5).clamp(-1.0, 1.0);
                            std::iter::repeat_n(v, usize::from(output_channels / channels))
                        })
                        .collect();
                    assert_eq!(actual, expected);
                }
            }
        }
    }

    #[tokio::test]
    async fn other_rates_layouts_tempos_and_aac_still_require_a_real_decoder() {
        let bogus = tempfile::NamedTempFile::new().unwrap();
        let pcm = |rate, channels| AudioEncoding::PcmS16Le {
            sample_rate: rate,
            channels,
        };
        for (encoding, output_rate, output_channels, speed) in [
            (pcm(24_000, 1), 48_000, 2, 1.0),
            (pcm(44_100, 6), 44_100, 1, 1.0),
            (pcm(44_100, 2), 44_100, 1, 1.25),
            (pcm(44_100, 1), 44_100, 6, 1.0),
            (pcm(44_100, 1), 44_100, 2, 1.25),
            (AudioEncoding::AacAdts, 44_100, 2, 1.0),
        ] {
            let cancel = CancellationToken::new();
            let writer = test_writer(output_rate, output_channels, 16);
            writer.activate(2);
            let stream = spawn_stream(encoding, &cancel, |_, _| async { Ok(()) });
            let marked = AtomicBool::new(false);
            let result = play_tts(
                bogus.path(),
                stream,
                &writer,
                2,
                TtsPlayback {
                    voice_volume: 1.0,
                    speed,
                    speech_progress: &marked,
                },
                &cancel,
            )
            .await;
            assert!(matches!(result, Err(DecodeError::Start(_))));
            assert!(!marked.load(std::sync::atomic::Ordering::Acquire));
        }
    }

    #[tokio::test]
    async fn matching_stream_surfaces_provider_error_without_erasing_already_queued_progress() {
        use crate::tts::TtsError;
        for has_audio in [false, true] {
            let cancel = CancellationToken::new();
            let writer = test_writer(44_100, 1, 128);
            writer.activate(17);
            let marker = AtomicBool::new(false);
            let stream = spawn_stream(
                AudioEncoding::PcmS16Le {
                    sample_rate: 44_100,
                    channels: 1,
                },
                &cancel,
                move |tx, token| async move {
                    if has_audio {
                        send_bytes(&tx, &token, &[0, 64]).await;
                    }
                    Err(TtsError::Protocol {
                        service: "fixture",
                        reason: "lost stream",
                    })
                },
            );
            let file = tempfile::NamedTempFile::new().unwrap();
            let result = play_tts(
                file.path(),
                stream,
                &writer,
                17,
                TtsPlayback {
                    speed: 1.0,
                    voice_volume: 1.0,
                    speech_progress: &marker,
                },
                &cancel,
            )
            .await;
            assert!(matches!(result, Err(DecodeError::Tts(_))));
            assert_eq!(marker.load(std::sync::atomic::Ordering::Acquire), has_audio);
            assert_eq!(
                writer.take_test_samples(),
                if has_audio { vec![0.5] } else { vec![] }
            );
        }
    }

    #[tokio::test]
    async fn matching_raw_pcm_rejects_partial_frame_without_padding_or_marking_speech() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let encoding = AudioEncoding::PcmS16Le {
            sample_rate: 44_100,
            channels: 2,
        };
        let (result, samples, marked) =
            collect_synthetic_speech(file.path(), encoding, vec![vec![1, 0, 2]], 44_100, 2, 1.0)
                .await;
        assert!(matches!(result, Err(DecodeError::Misaligned)));
        assert!(samples.is_empty());
        assert!(!marked);
    }

    #[tokio::test]
    async fn matching_pcm_starts_before_eof_and_cancels_backpressure_without_a_decoder() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let cancel = CancellationToken::new();
        let writer = test_writer(44_100, 1, 1);
        writer.activate(9);
        let marker = AtomicBool::new(false);
        let stream = spawn_stream(
            AudioEncoding::PcmS16Le {
                sample_rate: 44_100,
                channels: 1,
            },
            &cancel,
            |tx, token| async move {
                send_bytes(&tx, &token, &[1, 0, 2, 0]).await;
                token.cancelled().await;
                Ok(())
            },
        );
        let play = play_tts(
            file.path(),
            stream,
            &writer,
            9,
            TtsPlayback {
                speed: 1.0,
                voice_volume: 1.0,
                speech_progress: &marker,
            },
            &cancel,
        );
        tokio::pin!(play);
        let result = timeout(Duration::from_secs(2), async {
            loop {
                tokio::select! {
                    result = &mut play => break result,
                    _ = sleep(Duration::from_millis(1)) => {
                        if writer.queued_samples() == 1 {
                            assert!(marker.load(std::sync::atomic::Ordering::Acquire));
                            cancel.cancel();
                        }
                    }
                }
            }
        })
        .await
        .expect("full ring stalled cancellation");
        assert!(matches!(
            result,
            Err(DecodeError::Cancelled | DecodeError::Output(AudioError::Cancelled))
        ));
    }

    #[tokio::test]
    #[cfg_attr(
        not(windows),
        ignore = "requires compatible local FFmpeg; set DANMAKUVOICE_TEST_FFMPEG"
    )]
    async fn matching_pcm_matches_shipped_ffmpeg_for_all_s16_values() {
        // Never silently pass without a reference decoder. On the release
        // target use the tracked component, even in an ordinary cargo test.
        let exe = std::env::var_os("DANMAKUVOICE_TEST_FFMPEG")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/embedded/ffmpeg.exe")
            });
        assert!(
            exe.is_file(),
            "reference decoder missing: {}",
            exe.display()
        );
        let raw: Vec<u8> = (i16::MIN..=i16::MAX).flat_map(i16::to_le_bytes).collect();
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("fixture.s16");
        std::fs::write(&input, &raw).unwrap();
        for (channels, output_channels) in [(1_u16, 1_u16), (1, 2), (2, 2)] {
            let writer = test_writer(44_100, output_channels, 256);
            let mut reference = base_command(&exe).unwrap();
            reference
                .args([
                    "-f",
                    "s16le",
                    "-ar",
                    "44100",
                    "-ac",
                    &channels.to_string(),
                    "-i",
                ])
                .arg(&input);
            output_args(&mut reference, &writer, 1.0).unwrap();
            let decoded = reference.output().await.unwrap();
            assert!(decoded.status.success());
            let expected: Vec<_> = decoded
                .stdout
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b).to_bits())
                .collect();
            assert_eq!(
                expected.len(),
                65_536 * usize::from(output_channels) / usize::from(channels)
            );
            let (result, actual, marked) = collect_synthetic_speech(
                &input,
                AudioEncoding::PcmS16Le {
                    sample_rate: 44_100,
                    channels,
                },
                raw.chunks(1537).map(<[u8]>::to_vec).collect(),
                44_100,
                output_channels,
                1.0,
            )
            .await;
            result.unwrap();
            assert!(marked);
            assert_eq!(
                actual.iter().map(|s| s.to_bits()).collect::<Vec<_>>(),
                expected
            );
        }
    }

    #[tokio::test]
    async fn stereo_to_mono_stream_queues_its_first_frame_before_eof() {
        let file = tempfile::NamedTempFile::new().unwrap();
        let cancel = CancellationToken::new();
        let writer = test_writer(24_000, 1, 16);
        writer.activate(8);
        let marker = AtomicBool::new(false);
        let (release, wait_for_first) = oneshot::channel();
        let stream = spawn_stream(
            AudioEncoding::PcmS16Le {
                sample_rate: 24_000,
                channels: 2,
            },
            &cancel,
            |sender, token| async move {
                // One stereo frame split between transport packets. The
                // source withholds EOF until the sink captures the frame.
                send_bytes(&sender, &token, &[0, 64, 0]).await;
                send_bytes(&sender, &token, &[64]).await;
                let _ = wait_for_first.await;
                Ok(())
            },
        );
        let play = play_tts(
            file.path(),
            stream,
            &writer,
            8,
            TtsPlayback {
                speed: 1.0,
                voice_volume: 1.0,
                speech_progress: &marker,
            },
            &cancel,
        );
        let capture = async {
            while writer.queued_samples() != 1 {
                tokio::task::yield_now().await;
            }
            assert!(marker.load(std::sync::atomic::Ordering::Acquire));
            assert_eq!(
                writer.take_test_samples(),
                [std::f32::consts::FRAC_1_SQRT_2]
            );
            release.send(()).unwrap();
        };
        timeout(Duration::from_secs(3), async {
            let (outcome, ()) = tokio::join!(play, capture);
            outcome.unwrap();
        })
        .await
        .expect("stereo to mono must not wait for EOF before its first frame");
    }

    #[tokio::test]
    #[cfg_attr(
        not(windows),
        ignore = "requires compatible local FFmpeg; set DANMAKUVOICE_TEST_FFMPEG"
    )]
    async fn native_stereo_to_mono_matches_ffmpeg_after_gain_for_wav_and_raw_pcm() {
        let exe = std::env::var_os("DANMAKUVOICE_TEST_FFMPEG")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| {
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../desktop/embedded/ffmpeg.exe")
            });
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("fixture.s16");
        // Cover every input code in each channel, at different pairings; include
        // opposite polarity and full-scale pairs whose mix exceeds unity.
        let mut raw = Vec::new();
        for n in 0..=u16::MAX {
            raw.extend(n.to_le_bytes());
            raw.extend(n.wrapping_mul(19173).wrapping_add(713).to_le_bytes());
        }
        for (l, r) in [
            (i16::MIN, i16::MIN),
            (i16::MAX, i16::MAX),
            (i16::MAX, i16::MIN),
        ] {
            raw.extend(l.to_le_bytes());
            raw.extend(r.to_le_bytes());
        }
        std::fs::write(&input, &raw).unwrap();
        let mut reference = base_command(&exe).unwrap();
        reference
            .args(["-f", "s16le", "-ar", "24000", "-ac", "2", "-i"])
            .arg(&input);
        output_args(&mut reference, &test_writer(24_000, 1, 16), 1.0).unwrap();
        let decoded = reference.output().await.unwrap();
        assert!(decoded.status.success());
        assert_eq!(decoded.stdout.len(), raw.len());
        let expected: Vec<_> = decoded
            .stdout
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect();
        assert!(expected.iter().any(|s| *s > 1.0));
        let mut wav = streaming_wav()[..44].to_vec();
        wav[22..24].copy_from_slice(&2u16.to_le_bytes());
        wav[28..32].copy_from_slice(&96_000u32.to_le_bytes());
        wav[32..34].copy_from_slice(&4u16.to_le_bytes());
        wav[40..44].copy_from_slice(&(raw.len() as u32).to_le_bytes());
        wav.extend_from_slice(&raw);
        for (encoding, source) in [
            (
                AudioEncoding::PcmS16Le {
                    sample_rate: 24_000,
                    channels: 2,
                },
                &raw,
            ),
            (AudioEncoding::Wav, &wav),
        ] {
            for gain in [0.25, 1.0, 1.75] {
                // Pass an existing non-executable, ensuring this path does
                // not depend on spawning a decoder. Split interleaved frames.
                let (result, actual, marked) = collect_synthetic_speech(
                    &input,
                    encoding,
                    source.chunks(1537).map(<[u8]>::to_vec).collect(),
                    24_000,
                    1,
                    gain,
                )
                .await;
                result.unwrap();
                assert!(marked);
                assert_eq!(actual.len(), expected.len());
                for (index, (&sample, &reference)) in actual.iter().zip(&expected).enumerate() {
                    let want = (reference * gain).clamp(-1.0, 1.0);
                    assert_eq!(
                        sample.to_bits(),
                        want.to_bits(),
                        "frame {index}, gain {gain}"
                    );
                }
            }
        }
    }

    #[tokio::test]
    async fn resampled_wav_fallback_preserves_prefetched_pcm_and_excludes_riff_metadata() {
        let Some(ffmpeg) = std::env::var_os("DANMAKUVOICE_TEST_FFMPEG") else {
            return;
        };
        let decoder = std::path::PathBuf::from(ffmpeg);
        let pcm: Vec<u8> = (0..2_048u16)
            .flat_map(|i| i.wrapping_mul(7129).to_le_bytes())
            .collect();

        let mut wav = streaming_wav()[..44].to_vec();
        wav[40..44].copy_from_slice(&(pcm.len() as u32).to_le_bytes());
        // A padded metadata chunk before the format and another after data.
        wav.splice(12..12, b"JUNK\x03\0\0\0odd\0".iter().copied());
        let audio_offset = wav.len();
        wav.extend_from_slice(&pcm);
        wav.extend_from_slice(b"JUNK\x03\0\0\0end\0");
        let riff_size = (wav.len() - 8) as u32;
        wav[4..8].copy_from_slice(&riff_size.to_le_bytes());

        // The packet that completes the header also consumes whole frames and
        // retains one trailing byte; later packets split that frame and others.
        let split = audio_offset + 9;
        let wav_chunks = [
            vec![wav[..13].to_vec(), wav[13..split].to_vec()],
            wav[split..].chunks(19).map(<[u8]>::to_vec).collect(),
        ]
        .concat();
        let rate = 48_000;
        let (result, actual, marked) =
            collect_synthetic_speech(&decoder, AudioEncoding::Wav, wav_chunks, rate, 2, 1.0).await;
        result.unwrap();
        assert!(marked);

        // Raw PCM with the identical source layout exercises the very same
        // resampler, gain, sink and callback path but never the RIFF parser.
        let (result, expected, marked) = collect_synthetic_speech(
            &decoder,
            AudioEncoding::PcmS16Le {
                sample_rate: 24_000,
                channels: 1,
            },
            vec![pcm],
            rate,
            2,
            1.0,
        )
        .await;
        result.unwrap();
        assert!(marked);
        assert_eq!(expected.len(), 2_048 * 2 * 2);
        assert_eq!(actual.len(), expected.len(), "resampled PCM length differs");
        for (i, (a, e)) in actual.into_iter().zip(expected).enumerate() {
            assert_eq!(a.to_bits(), e.to_bits(), "resampled PCM sample {i}");
        }
    }

    fn streaming_wav() -> Vec<u8> {
        let frames = 24_000usize;
        let mut wav = Vec::with_capacity(44 + frames * 2);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&u32::MAX.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&24_000u32.to_le_bytes());
        wav.extend_from_slice(&48_000u32.to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&u32::MAX.to_le_bytes());
        for index in 0..frames {
            let sample: i16 = if (index / 120) % 2 == 0 { 1200 } else { -1200 };
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    #[tokio::test]
    async fn real_ffmpeg_begins_before_source_finishes() {
        assert_first_pcm_before_eof(AudioEncoding::Wav, streaming_wav(), 44 + 24_000).await;
    }

    #[tokio::test]
    async fn raw_pcm_at_non_default_speed_begins_before_source_finishes() {
        assert_first_pcm_before_eof(
            AudioEncoding::PcmS16Le {
                sample_rate: 24_000,
                channels: 1,
            },
            streaming_wav()[44..].to_vec(),
            24_000,
        )
        .await;
    }

    async fn assert_first_pcm_before_eof(encoding: AudioEncoding, input: Vec<u8>, split: usize) {
        let Some(ffmpeg) = std::env::var_os("DANMAKUVOICE_TEST_FFMPEG") else {
            return;
        };
        let path = std::path::PathBuf::from(ffmpeg);
        let (first_tx, first_rx) = oneshot::channel();
        let (release_tx, release_rx) = oneshot::channel();
        let cancel = CancellationToken::new();
        let stream = spawn_stream(encoding, &cancel, move |sender, token| async move {
            send_bytes(&sender, &token, &input[..split]).await;
            let _ = first_tx.send(());
            let _ = release_rx.await;
            send_bytes(&sender, &token, &input[split..]).await;
            Ok(())
        });
        let writer = test_writer(48_000, 2, 400_000);
        writer.activate(7);
        let task_writer = writer.clone();
        let task_cancel = cancel.clone();
        let mut task = tokio::spawn(async move {
            let speech_progress = AtomicBool::new(false);
            play_tts(
                &path,
                stream,
                &task_writer,
                7,
                TtsPlayback {
                    speed: 1.5,
                    voice_volume: 1.0,
                    speech_progress: &speech_progress,
                },
                &task_cancel,
            )
            .await
        });
        timeout(Duration::from_secs(3), first_rx)
            .await
            .unwrap()
            .unwrap();
        let mut first_audio = false;
        for _ in 0..200 {
            if writer.queued_samples() > 0 {
                first_audio = true;
                break;
            }
            sleep(Duration::from_millis(10)).await;
        }
        assert!(
            first_audio,
            "FFmpeg produced no PCM before source completion"
        );
        let _ = release_tx.send(());
        let mut samples = 0usize;
        let result = timeout(Duration::from_secs(10), async {
            loop {
                tokio::select! {
                    result = &mut task => break result,
                    _ = sleep(Duration::from_millis(5)) => samples += writer.take_test_samples().len(),
                }
            }
        }).await.unwrap().unwrap();
        assert!(result.is_ok(), "FFmpeg pipeline failed: {result:?}");
        samples += writer.take_test_samples().len();
        assert!(
            samples > 48_000,
            "decoded and resampled samples were missing"
        );
    }

    #[tokio::test]
    async fn disconnected_output_stops_a_backpressured_ffmpeg_pipeline() {
        let Some(ffmpeg) = std::env::var_os("DANMAKUVOICE_TEST_FFMPEG") else {
            return;
        };
        let input = vec![0x20u8; 24_000 * 2 * 3];
        let cancel = CancellationToken::new();
        let stream = spawn_stream(
            AudioEncoding::PcmS16Le {
                sample_rate: 24_000,
                channels: 1,
            },
            &cancel,
            move |sender, token| async move {
                send_bytes(&sender, &token, &input).await;
                Ok(())
            },
        );
        let writer = test_writer(48_000, 1, 512);
        writer.activate(23);
        let task_writer = writer.clone();
        let task_cancel = cancel.clone();
        let task = tokio::spawn(async move {
            let speech_progress = AtomicBool::new(false);
            play_tts(
                Path::new(&ffmpeg),
                stream,
                &task_writer,
                23,
                TtsPlayback {
                    speed: 1.0,
                    voice_volume: 1.0,
                    speech_progress: &speech_progress,
                },
                &task_cancel,
            )
            .await
        });
        timeout(Duration::from_secs(5), async {
            while writer.queued_samples() == 0 {
                sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("FFmpeg never produced PCM");
        writer.disconnect_test_device();
        let result = timeout(Duration::from_secs(5), task)
            .await
            .expect("disconnected output left FFmpeg running")
            .unwrap();
        assert!(matches!(
            result,
            Err(DecodeError::Output(AudioError::Disconnected))
        ));
        writer.deactivate_if(23);
        assert!(
            writer
                .render_test_frames(512)
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }
}
