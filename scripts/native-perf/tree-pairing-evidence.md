# Offline JSONL tree comparison

The input is **fabricated process counters**, not a run of DanmakuVoice or OBS.
This tests the analyzer itself. The one-pass matcher keeps only adjacent
observations from each strictly ordered stream. A candidate must be strictly
closer than both adjacent observations in the opposite stream; ties in either
direction are not pairs. Both streams are exhausted and validated before a
report is returned, even if one ends much earlier.

For A app samples, B OBS samples, peak tree width P, and M matched samples,
timestamp pairing takes O(A+B) operations (excluding parsing and PID checks).
Previously each app row performed up to two binary searches. Compacting the
JSONL streams now retains O(P+M) state, rather than retaining PID sets for
every selected row. Complete metric values are kept to calculate **exact**
medians, whose sorting costs up to O(M log M). This is not constant memory;
ordinary JSON arrays are still decoded eagerly.

## Checked in the Windows x64 offline workspace

Python 3.14.0; baseline `497feda`. Each stream had 2,048 rows at 4 ms intervals;
the second stream's timestamps were offset by 1 ms. Trees had 16 processes
each. The input was produced and JSON-encoded/decoded lazily in both versions.

| Version / order | Peak Python-traced allocation (bytes) |
| --- | ---: |
| Baseline, 1st | 5,166,882 |
| Candidate, 2nd | 551,204 |
| Candidate, 3rd | 551,204 |
| Baseline, 4th | 5,166,530 |

All four report dictionaries were equal, with 2,048 complete disjoint pairs.
This measures allocations observed by Python's `tracemalloc`, including the
fixture generator and JSON decoder; it is not process RSS, CPU utilization,
startup, OBS overlay cost or application memory savings.

Run the deterministic regressions from the repository root:

```text
python -B scripts/native-perf/compare_tree_memory.py --self-test
python -B scripts/native-perf/test_compare_tree_memory.py
```

For the allocation comparison, run the following Python from the repository
root (`python -B -` with the snippet on stdin). It reads only the indicated
version of the analyzer from local Git, and writes no fixture files.

```python
import gc, json, subprocess, sys, tracemalloc, types
sys.path.insert(0, "scripts/native-perf")
from test_compare_tree_memory import tree
import compare_tree_memory as new

src = subprocess.check_output(["git", "show", "497feda:scripts/native-perf/compare_tree_memory.py"])
old = types.ModuleType("baseline")
exec(compile(src, "baseline", "exec"), old.__dict__)

def read(mod, base):
    return mod.json_lines(json.dumps(tree(4*i + (base == 200), base, width=16)) + "\n"
                          for i in range(2048))

expected = None
for label, mod in [("base", old), ("new", new), ("new", new), ("base", old)]:
    gc.collect()
    tracemalloc.start()
    report = mod.compare(read(mod, 100), read(mod, 200), "live", 1)
    peak = tracemalloc.get_traced_memory()[1]
    tracemalloc.stop()
    if expected is None:
        expected = report
    assert report == expected and report["matchedDisjointPairs"] == 2048
    print(label, peak)
```
