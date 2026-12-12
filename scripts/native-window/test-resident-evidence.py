"""Small offline negative controls. Run with python -B test-resident-evidence.py."""
import json
import runpy
import unittest
from pathlib import Path

bench = runpy.run_path(str(Path(__file__).with_name("compare-resident.py")))
ev = bench["ev"]
active = bench["active"]
metrics = bench["metrics"]


class ResidentChecks(unittest.TestCase):
    def test_readback_is_not_a_projection(self):
        history = dict(session_id="room-a", room_id=77, messages=5)
        reply = dict(id=20, live=dict(history=history, room=77, running=True),
                     ui=dict(**history, last_sequence=5, at_us=160))
        ev.view(reply, history, 160)
        for field, stale in (("session_id", "room-b"), ("messages", 4), ("last_sequence", 4),
                             ("room_id", 78), ("at_us", 159)):
            with self.subTest(field=field), self.assertRaises(ValueError):
                ev.view({**reply, "ui": {**reply["ui"], field: stale}}, history, 160)
        history["messages"] = 0
        reply["ui"].update(messages=0, last_sequence=None)
        ev.view(reply, history)

    def test_full_schedule_and_warmup(self):
        self.assertEqual(len(set(bench["SUITES"]["Full"])), 27)
        self.assertEqual(bench["timeline"]("idle", 72), [])
        self.assertEqual(len(bench["timeline"]("stream", 7)), 8)
        self.assertEqual(bench["timeline"]("burst", 7), [[t, 12, 100] for t in (150, 2250, 4350)])

    def test_exact_pcm_and_empty_callback_window(self):
        samples = dict(input=[[1, 150000, 150001]], pcm=[[1, 150001, 151000, 191000, 960]],
                       cancelled=0, faults=0)
        after = dict(samples=samples, busy=False, pending=0, playing=False, old_open=0, now_us=500000)
        args = ([[150, 1, 40]], dict(now_us=0), after, 1)
        self.assertEqual(active.measure(active.windows(*args), [])["no_callback"], 1)
        samples["pcm"][0][4] -= 1
        with self.assertRaises(ValueError):
            active.windows(*args)

    def test_gpu_engine_sum_and_missing_counters(self):
        procs = [dict(group=group, pid=pid, cpuOneCorePercent=3, privateWorkingSetBytes=20,
                      privateBytes=30, handles=5) for pid, group in ((1, "main"), (2, "tts"))]
        gpu = [dict(counter="utilization percentage", instance=f"pid_{pid}_luid_{eng}", value=v)
               for pid, eng, v in ((1, "a", 7), (2, "a", 5), (1, "b", 11))]
        gpu += [dict(counter=key+" usage", value=10) for key in ("dedicated", "shared")]
        rows = [dict(seconds=t, processes=procs, gpu=gpu,
                     privateWorkingSetCoverage=dict(expectedProcesses=2)) for t in range(0, 72, 2)]
        result = metrics.perf(rows)
        self.assertEqual(result["gpu"], 12)
        self.assertEqual(result["cpu_n"], 35)
        ev.coverage(result, 72, 1)
        rows[4]["gpuError"] = "missing"
        with self.assertRaises(ValueError):
            ev.coverage(metrics.perf(rows), 72, 1)
        rows[4]["gpuError"] = None
        rows[4]["gpu"] = gpu + [dict(counter="utilization percentage", value=None)]
        with self.assertRaises(ValueError):
            ev.coverage(metrics.perf(rows), 72, 1)

    def test_video_memory_needs_unique_matching_process_adapter_and_node(self):
        single = {"luid": [-1, 16], "node": 0, "local": 20 << 20, "nonlocal": 10 << 20}
        other = dict(single, luid=[0, 17])
        video = dict(adapters=[single, other])
        counter = dict(counter="dedicated usage",
                       instance="pid_32_luid_0xffffffff_0x00000010_phys_0", value=42)
        rows = [dict(gpu=[counter])]
        read = metrics.process_video_memory
        self.assertEqual(read(video, rows, 32), dict(
            dxgi_local=20., dxgi_nonlocal=10., dxgi_luid=[-1, 16], dxgi_node=0))
        self.assertIsNone(read(video, rows, 3))
        self.assertIsNone(read(video, [], 32))
        self.assertIsNone(read(dict(error="DXGI"), rows, 32))
        self.assertIsNone(read(dict(adapters=[dict(single, node=1)]), rows, 32))
        self.assertIsNone(read(dict(adapters=[single, single]), rows, 32))
        self.assertIsNone(read(video, [dict(gpu=[counter, dict(
            counter, instance="pid_32_luid_0x00000000_0x00000011_phys_0")])], 32))
        with self.assertRaises(ValueError):
            read(dict(adapters=[dict(single, local=-1)]), rows, 32)

    def test_display_clock_is_independent_of_client_dimensions(self):
        trace = [{"displayMode": [3024, 1900, 120]}] * 3
        self.assertEqual(ev.display_mode(trace), "3024x1900@120")
        for changed in ([], None, [3024, 1900, 0], [3024, 1900, 1], [3024, 1900, 60], [3840, 2160, 120]):
            with self.subTest(mode=changed), self.assertRaises(ValueError):
                ev.display_mode([*trace, {"displayMode": changed}])
        for samples in ([{}], [], [*trace, {}], [{"displayMode": [1920, 1080, True]}]):
            with self.assertRaises(ValueError):
                ev.display_mode(samples)
        self.assertIsNone(ev.display_mode([{}], pilot=True))

    def test_visible_child_stays_at_full_size(self):
        main = dict(pid=1, hwnd=10, foreground=False, visible=False,
                    iconic=False, dpi=96, client=[0, 0, 1040, 740])
        overlay = dict(pid=1, hwnd=20, foreground=False, visible=True,
                       iconic=False, dpi=96, client=[500, 0, 1920, 1080])
        states = [dict(main=main, overlay=overlay.copy(), ms=t, peer=True,
                       placement={"hwnd": 30}) for t in range(0, 3001, 500)]
        ev.states_ok(states, "tray", True, 1, 3)
        states[1]["peer"] = False
        with self.assertRaises(ValueError):
            ev.states_ok(states, "tray", True, 1, 3)
        states[1]["peer"] = True
        states[3]["placement"]["hwnd"] = 31
        with self.assertRaises(ValueError):
            ev.states_ok(states, "tray", True, 1, 3)
        states[3]["placement"]["hwnd"] = 30
        states[2]["overlay"]["client"] = [500, 0, 960, 540]
        with self.assertRaises(ValueError):
            ev.states_ok(states, "tray", True, 1, 3)


class ExtendedSoakChecks(unittest.TestCase):
    soak = runpy.run_path(str(Path(__file__).with_name("summarize-soak.py")))

    def test_replacement_room_needs_a_complete_trace_and_matching_receipts(self):
        events = []
        for i in range(1, 8):
            for stage in ("min-off", "tray-on", "min-on", "tray-off"):
                name = f"room{i}-{stage}"
                lost = int(i == 3 and stage in ("min-off", "min-on"))
                events.append(dict(kind="soak-load", details=dict(name=name, wrong=lost)))
                if lost:
                    events.append(dict(kind="soak-peer-loss", details=dict(name=name, cycle=i, samples=1)))
            events.append(dict(kind="soak-room", details=dict(cycle=i, rejected=i == 3,
                                                               accepted=i-int(i >= 3))))
        options = dict(quick=False, cycles=6, bursts=250, duration=151, rest=12, extraRooms=1)

        def classify(rows, cycles=7, **overrides):
            return self.soak["classify_rooms"](rows, dict(options={**options, **overrides}),
                                               cycles, False, 250, 151, 12)

        self.assertEqual(classify(events), [3])
        for invalid in (events[:-1], events + events[-1:],
                        [e for e in events if e["kind"] != "soak-peer-loss"],
                        [e for e in events if e["kind"] != "soak-room"]):
            with self.assertRaises(ValueError):
                classify(invalid)
        with self.assertRaises(ValueError):
            classify(events, 6)
        with self.assertRaises(ValueError):
            classify(events, extraRooms=0)
        events[-1]["details"]["accepted"] -= 1
        with self.assertRaises(ValueError):
            classify(events)

    def test_rejected_room_cannot_hide_output_or_application_faults(self):
        main = dict(pid=1, hwnd=10, foreground=False, visible=False,
                    iconic=False, dpi=96, client=[0, 0, 1040, 740])
        overlay = dict(pid=1, hwnd=20, foreground=False, visible=True,
                       iconic=False, dpi=96, client=[500, 0, 1920, 1080])
        states = [dict(main=main, overlay=overlay, ms=t, peer=t != 1000,
                       placement={"hwnd": 30} if t != 1000 else None) for t in range(0, 3001, 500)]

        def check(rows, lost=1):
            self.soak["check_rejected"](rows, "tray", True, 1, 3, lost)

        check(states)
        with self.assertRaises(ValueError):
            ev.states_ok(states, "tray", True, 1, 3)
        with self.assertRaises(ValueError):
            check(states, 2)
        with self.assertRaises(ValueError):
            check([dict(states[0], peer=False, placement=None), *states[1:]], 2)
        for fault in (dict(overlay=None), dict(main=dict(main, foreground=True)),
                      dict(overlay=dict(overlay, foreground=True)), dict(overlay=dict(overlay, hwnd=99)),
                      dict(placement={"hwnd": 30}), dict(ms=4000)):
            with self.assertRaises(ValueError):
                check([*states[:2], {**states[2], **fault}, *states[3:]])


class IsolatedScenarioChecks(unittest.TestCase):
    runner = runpy.run_path(str(Path(__file__).with_name("run-resident-matrix.py")))

    def test_schedule_uses_every_scenario_and_is_balanced(self):
        schedule = self.runner["schedule"]()
        self.assertEqual(len(schedule), 27 * 6)
        self.assertEqual(set(scene for scene, _ in schedule), set(bench["SUITES"]["Full"]))
        for name in bench["SUITES"]["Full"]:
            self.assertEqual(bench["SUITES"][name], [name])
            self.assertEqual([slot for scene, slot in schedule if scene == name],
                             ["a1", "b1", "b2", "a2", "a3", "b3"])

    def test_automatic_retry_requires_recorded_interruption(self):
        scene = "covered-stream-on"
        trace = [dict(kind="interrupted", details=dict(name=scene)),
                 dict(kind="failed", details="Foreground transfer during " + scene),
                 dict(kind="exit", details=0)]
        retry = self.runner["lost_focus"]
        self.assertTrue(retry(trace, scene))
        self.assertFalse(retry(trace[1:], scene))
        self.assertFalse(retry(trace, "tray-stream-on"))
        self.assertFalse(retry(trace[:-1], scene))
        self.assertFalse(retry([dict(kind="forced-test-cleanup")] + trace, scene))
        trace[1]["details"] = "PCM sequence mismatch"
        self.assertFalse(retry(trace, scene))

    def test_initial_state_retry_distinguishes_ownership_from_an_overlay_failure(self):
        scene = "min-stream-on"
        data = dict(main=dict(foreground=False, visible=True, iconic=True), peer=False,
                    overlay=dict(foreground=False, visible=True, iconic=False))

        def retry():
            msg = f"Initial window state incorrect for {scene}. {json.dumps(data)}"
            return self.runner["lost_focus"]([dict(kind="failed", details=msg),
                                              dict(kind="exit", details=0)], scene)

        self.assertTrue(retry())
        data["main"]["foreground"] = True
        self.assertFalse(retry())
        data["main"]["foreground"] = False
        data["overlay"]["visible"] = False
        self.assertFalse(retry())
        data["overlay"] = None
        self.assertFalse(retry())

    def test_sparse_samples_keep_median_and_raw_maximum_but_not_tails(self):
        row = dict(pcm=2, first=2.5, first95=4, first99=4, jitter95=3,
                   root=5, child=100, root_draw95=1, child_draw95=2,
                   first_p95_ms=6, gap_p95_ms=7, gap_p99_ms=8, gap_max_ms=9, tail_p95_ms=5)
        bench["suppress_short_tails"](row, dict(first_n=2, gap_n=20, tail_n=2))
        for key in ("first95", "first99", "jitter95", "first_p95_ms", "gap_p99_ms", "tail_p95_ms", "root_draw95"):
            self.assertIsNone(row[key])
        self.assertEqual((row["first"], row["child_draw95"], row["gap_p95_ms"], row["gap_max_ms"]),
                         (2.5, 2, 7, 9))

    def test_daily_timeline_is_sparse_except_for_one_short_cluster(self):
        timeline = bench["timeline"]
        self.assertEqual(timeline("sparse", 7), [[1500, 1, 740]])
        self.assertEqual(timeline("sparse", 72), [[1500, 1, 740], [37500, 1, 740]])
        self.assertEqual(len(timeline("sparse", 3600)), 100)
        self.assertEqual(timeline("cluster", 72), [[150, 6, 400]])
        self.assertEqual(timeline("cluster", 3), [[150, 6, 400]])
        with self.assertRaises(ValueError):
            timeline("misspelled", 72)

    def test_daily_is_separate_from_the_full_schedule(self):
        scenes = self.runner["DAILY"]
        self.assertEqual(scenes, ["min-idle-off", "min-sparse-off", "beside-cluster-off",
                                  "tray-idle-on", "tray-stream-on"])
        schedule = self.runner["schedule"]
        self.assertEqual(len(schedule(scenes)), 30)
        for scene in scenes:
            self.assertEqual(bench["SUITES"][scene], [scene])
            self.assertEqual([s for n, s in schedule(scenes) if n == scene],
                             ["a1", "b1", "b2", "a2", "a3", "b3"])
        with self.assertRaises(ValueError):
            schedule(scenes[:-1])
        with self.assertRaises(ValueError):
            self.runner["validate_matrix"]([], scenes)

    def test_matrix_requires_order_and_common_binaries(self):
        matrix, validate = [], self.runner["validate_matrix"]
        for i, scene in enumerate(self.runner["SCENES"]):
            sequence, evidence = [], []
            for j, v in enumerate("ABBAAB"):
                sequence.append((i*12+j*2+1, i*12+j*2+2, v))
                evidence.append(dict(variant=v, binary="bin-" + v, plan=dict(
                    scripts={"driver": "digest"}, options=dict(suite=scene, only=False,
                    phases=[scene], duration=72, warmup=7))))
            matrix.append(dict(scope=scene, measurements=[dict(display_mode="3024x1900@120", dpi=192) for _ in range(6)], pilot=False,
                               sequence=sequence, evidence=evidence))
        validate(matrix)
        for wrong in (matrix[1:], matrix[::-1], [*matrix, matrix[0]]):
            with self.assertRaises(ValueError):
                validate(wrong)
        matrix[2]["measurements"][1]["display_mode"] = "3024x1900@60"
        with self.assertRaises(ValueError):
            validate(matrix)
        matrix[2]["measurements"][1]["display_mode"] = "3024x1900@120"
        evidence = matrix[-1]["evidence"][4]
        evidence["binary"] = "another build"
        with self.assertRaises(ValueError):
            validate(matrix)
        evidence["binary"] = "bin-A"
        evidence["plan"]["options"]["only"] = True
        with self.assertRaises(ValueError):
            validate(matrix)
        evidence["plan"]["options"]["only"] = False
        matrix[-1]["sequence"][0] = matrix[-2]["sequence"][0]
        with self.assertRaises(ValueError):
            validate(matrix)


if __name__ == "__main__":
    unittest.main()
