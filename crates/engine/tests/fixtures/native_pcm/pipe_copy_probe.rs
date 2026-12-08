//! Compile only inside the test clone's ffmpeg module; see measure-pipe.ps1.
use super::*;
use crate::audio::test_writer;
use std::{hint::black_box, time::Instant};

#[tokio::test]
async fn paired_pipe_buffering() {
    let channels = 2;
    let floats: Vec<f32> = (0..131_072)
        .map(|i| ((i % 257) as f32 - 128.0) / 128.0)
        .collect();
    let source: Vec<u8> = floats.iter().flat_map(|s| s.to_le_bytes()).collect();
    let cancel = CancellationToken::new();
    let writer = test_writer(48_000, channels, floats.len());
    let mut old_times = Vec::new();
    let mut new_times = Vec::new();
    for i in 0..105 {
        let mut record = [0; 2];
        let old_first = i % 2 == 0;
        for is_old in [old_first, !old_first] {
            writer.activate(45);
            let bytes = black_box(source.as_slice());
            let start = Instant::now();
            if is_old {
                crate::baseline_ffmpeg::read_pcm(bytes, &writer, 45, 1.0, &cancel, None)
                    .await
                    .unwrap();
            } else {
                read_pcm(bytes, &writer, 45, 1.0, &cancel, None)
                    .await
                    .unwrap();
            }
            record[usize::from(!is_old)] = start.elapsed().as_nanos();
            assert_eq!(writer.take_test_samples(), floats);
        }
        if i >= 4 {
            old_times.push(record[0]);
            new_times.push(record[1]);
        }
    }
    old_times.sort_unstable();
    new_times.sort_unstable();
    println!(
        "pcm_pipe_ns bytes={} pairs={} median_old={} median_new={} p95_old={} p95_new={}",
        source.len(),
        old_times.len(),
        old_times[50],
        new_times[50],
        old_times[95],
        new_times[95]
    );
}
