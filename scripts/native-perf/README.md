# Native candidate: offline history A/B

From the Windows checkout, with the pinned offline Rust toolchain, cached project dependencies, a matching MSVC SDK, Python 3.11+ and the baseline Git object already present:

```powershell
python scripts/native-perf/run_history.py --events 100000 --queries 40 --pairs 6 --output target/history-ab-01.json
```

The runner needs **no checkout switch, network, app launch, writable baseline, FFmpeg process, saved account, audio device, or user database**. It materializes the baseline engine, desktop manifest and workspace metadata from the *local Git object database* in a fresh temporary directory under `target/native-history-perf`. It builds two Windows x64 release test executables with the same dependencies, flags, manifest and fixture. Only `crates/engine/src/live_history.rs` differs. Input is taken once from each version and SHA-256 labeled. The test is appended only to the private copies. A missing dependency or compiler fails the run; do not swap toolchains or shorten the fixture to declare success. The JSON file is create-new. Build caches under `target` may be reused.

Each matched pair launches two fresh processes. Order alternates across pairs. Each process ingests synthetic in-memory messages, then runs independent correctness-checked workloads: a newest-first 32-message page, a one-message viewer far back in history, an absent viewer and a recent unique-speaker count. Every query is warmed once. Latencies are **batch means** in ns per call; “median” is the median across process runs, not P50/P95 of individual calls. Ingest includes constructing the fixture and pushing it; `events / (ingest_including_fixture_ns * 1e-9)` is not network/SQLite throughput. Private committed bytes before/after ingest are for the test process; these are not application working set. The dataset favors repeated speakers (129 identities); this is not a survey of live Bilibili rooms.

The candidate keeps a viewer's first event index inline and one increasing list of `usize` entries if they speak again (plus spare vector capacity), as well as their maximum observed timestamp. There is one viewer hash table, not separate speaker and count tables. This trades memory for random access; do not report universal memory savings. Unfiltered pages visit at most the clamped result count. For N events, V speaking viewers, K events for one viewer and L results, an existing viewer page now needs an expected O(1) table lookup plus O(log K + L); a missing viewer needs one lookup; interval distinct counts are O(V) without building a set. Rebuilding the index at broadcast rotation costs O(N). The full session remains in memory; no history/body is dropped or written to disk by this optimization.

### Measured on 2026-12-08

[Raw paired samples and build identities](history-ab-windows-20261208.json), Windows 11 build 26300 x64, rustc 1.98.1, 6 pairs, 100,000 synthetic events, 40 calls per query per process. Other builds were running on this computer; these latency figures are not release gates.

| Metric | Baseline ff2747b5 | Candidate index |
| --- | ---: | ---: |
| Ingest including fixture creation | 20.286 ms | 18.158 ms |
| Newest 32-message page | 2.004 µs | 1.891 µs |
| Rare viewer (only first message) | 3.218 ms | 0.190 µs |
| No such viewer | 3.273 ms | 0.057 µs |
| Unique speakers since last two messages | 46.606 µs | 0.070 µs |
| Full test process private commit | 39,700,480 B | 41,320,448 B |

The index increased the full fixture process's median private commit by **1.54 MiB**. It neither shrinks the stored event payload nor reduces the lifetime of the archive.

### Adversarial fixture: unique viewers and broadcast rotation

```powershell
python scripts/native-perf/run_history.py --scenario unique-rotation --events 100001 --queries 40 --pairs 6 --output target/history-unique-rotation.json
```

The scenario uses one distinct synthetic viewer per event and interleaves newer observations with observations below the cutoff. It checks exact retention, session replacement, old cursor rejection, new sequence ordering and oldest-viewer lookup, and times ingest, rotation and the mean of a warmed post-rotation query batch. Data is in memory; no TCP, SQLite, OBS, UI or device result can be inferred. The baseline must have the original two-member workspace layout; a newer layout is rejected before compilation.

[Windows x64 Release measurements, 2026-12-09](history-unique-rotation-windows-20261209.json): all six alternating pairs agreed on 25,000 retained events from 100,001 synthetic viewers. The median synchronous `begin_broadcast` call was 18.95 ms before and 12.31 ms after, and ingest including fixture construction was 43.64 ms vs 34.18 ms. The median of each process's warmed 50-call page-query means was 1.439 ms vs 168 ns (including assertions), not a per-request percentile. Other host activity was not controlled. The experiment compares only the archive module, identified by its content hashes; it does not measure concurrent lock contention or a whole stream.

For end-to-end startup, process-tree CPU/memory and GPU, use the separate isolated launch and GPU tools. `scripts/measure-native-gpu.ps1 -RootProcessId <PID> -Seconds 20 -OutputJson <new-file>` observes an *already running test instance*. English PDH counters avoid dependence on English display names. Engine utilization is the busiest hardware engine after aggregating same-engine PID shares for stable observed identities. An unavailable rate, disappearing/reused root or no matching instance is unknown, not zero. If a child exists only between snapshots, the sample cannot account for it. It is not a synthetic stressor or a replacement for Windows graphics/long-session/real-account acceptance.


## Viewer-index allocation and ingestion

```powershell
python scripts/native-perf/run_history.py --baseline-module c8b7eef --scenario viewer-keys --events 100000 --pairs 6 --output target/history-key-ab.json
```

The two memory-only implementations use the same legacy build host, fixture, flags and
system allocator. Only the archive module is swapped. The previous module and host
commits are reported separately. Four cases ingest 100,000 preconstructed chat events:
numeric IDs vs anonymous fallback names, with 64 recurring identities vs 100,000
singletons. Counts are successful alloc, alloc_zeroed or realloc calls by the ingesting
thread during push, not bytes, allocation lifetime or process RSS. Timings include the
instrumented allocator, archive bookkeeping and release of the consumed input vector;
they exclude constructing the synthetic events and the subsequent checks. The test
verifies unique counts and filtered cursor results; no network, SQLite or audio is used.

[Windows x64 Release, six alternating pairs](history-viewer-keys-windows-20261209.json):
repeated IDs went from 100,726 allocations/reallocations to 726; unique IDs from
190,033 to 32; repeated names from 200,726 to 790; unique names from 200,032 to
100,032. Median instrumented ingest times, in the same order, were 14.01 → 10.48,
27.68 → 15.11, 17.45 → 11.69 and 29.08 → 24.16 ms. Host workload was not
controlled. These measurements are not end-to-end live throughput or memory usage.


## Reader availability during a room switch

```powershell
python scripts/native-perf/run_history.py --baseline-module d9bd4e1 --scenario room-retirement --events 100000 --pairs 6 --output target/history-room-retirement.json
```

Both test processes load 100,000 synthetic messages and unique viewers in one
room before switching to an empty room. A temporary test allocator pauses the
very first retired message's string deallocation. On a separate thread the
fixture deterministically checks whether the shared archive mutex is already
available, then releases the deallocator and times a public `stats()` read of the
new room. A timeout fails the test rather than silently presenting a misleading
result. The candidate must expose only the new empty room during teardown,
reject the previous session's cursor, and preserve new-room writes on reconnect.
The paused interval itself is excluded from the read timing. This measures an
instrumented, synthetic two-thread contention case, not startup latency,
total reset work, network throughput or ordinary in-room frame rate.

[Windows x64 Release, six alternating pairs](history-room-retirement-windows-20261209.json):
all six baseline processes held the archive mutex during retirement of the
first old message; all six candidate processes had already published the new
empty room and released it. The median time to read its stats once the test
released the deallocator was 5.00 ms vs 0.0003 ms. Sub-microsecond values are
near timer resolution. The deterministic result is lock availability, not the
timing ratio. The caller completing the room change still frees the archive.

## Reader availability and index work during a same-room broadcast rotation

```powershell
python scripts/native-perf/run_history.py --baseline-module e40611a --scenario broadcast-rotation --events 100000 --pairs 6 --output target/history-broadcast-rotation.json
```

The test uses distinct synthetic viewers and alternating low/high observation
times. If all events are newer than or exactly at the cutoff, the candidate
retains the vector and index unchanged; publication is O(1). If all are older,
the candidate swaps in an empty archive under the mutex before synchronously
freeing the old vector and index on the caller. It discards the old capacities
as well as the rows; subsequent ingest allocates new capacity as needed. As in
the room-switch probe, pausing one known string's free establishes whether the
new session is already readable, without racing the scheduler. The probe also
appends to the new archive during that pause; the append must survive teardown.
If only some survive, compaction and reindexing are still linear and remain
under the mutex; only the replaced viewer index is then freed outside the lock.

Counts are successful allocation/reallocation calls on the same thread during
rotation, not bytes, resident memory, or allocations during initial fixture
construction. The ingest timings cover pushing preconstructed input and freeing
its container. The test's throughput is not live traffic, and end-to-end reset
still includes deallocation. No account, network, OBS, or real media is used.

[Windows x64 Release, six alternating pairs](history-broadcast-rotation-windows-20261209.json),
100,000 rows per case, baseline `e40611a` and candidate `9383468`:

| Metric | Baseline | Candidate |
| --- | ---: | ---: |
| Keep all: synchronous rotation | 6.196 ms | 4.8 µs |
| Keep all: allocation/reallocation calls | 17 | 1 |
| Discard all: archive lock available during the first old string's free | 0 / 6 | 6 / 6 |
| Discard all: reader after the deallocator was released | 4.276 ms | 0.15 µs |
| Keep half: synchronous rotation | 5.821 ms | 5.774 ms |
| Keep-all case: ingest before rotation | 14.890 ms | 14.862 ms |
| Keep-half case: ingest before rotation | 14.468 ms | 14.602 ms |

Timings are process-level medians; the smallest reader times are near clock
resolution. Other tasks on the host were not controlled. The deterministic
findings are the keep-all allocation reduction and discard-all lock availability,
not slight timing differences in ingest or partial rotation.
