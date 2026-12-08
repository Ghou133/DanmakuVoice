"""Offline coverage check of the legacy Rust dispatch table, not a UI or RC test."""
from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BASE = "ff2747b5bf40dc2666fde36343b77f6155193dc6"
QUOTE = re.compile(r'"([a-z][a-z0-9._]*)"')


def baseline(name: str) -> str:
    # Do not traverse user data, inspect remotes, or fetch a missing object.
    result = subprocess.run(
        ["git", "--no-lazy-fetch", "show", f"{BASE}:crates/desktop/src/{name}.rs"],
        cwd=ROOT, check=True, capture_output=True, encoding="utf-8",
    )
    return result.stdout


def commands() -> set[str]:
    app = baseline("app")
    # Only direct action arms at this depth, not nested payload enum matches.
    region = app.split("    async fn execute(", 1)[1].split("    fn local_service_endpoint(", 1)[0]
    arms = re.findall(r'^ {12}("[a-z._]+"(?:\s*\|\s*"[a-z._]+")*)\s*=>', region, re.MULTILINE)
    seen = {s for arm in arms for s in QUOTE.findall(arm)}
    # Known explicitly delegated namespaces, not error messages or test fixtures.
    for module, namespace in [("broadcast", "broadcast"), ("chat_send", "chat"), ("moderation", "moderation")]:
        implementation = baseline(module).split("#[cfg(test)]\nmod tests", 1)[0]
        seen.update(re.findall(r'"(bili\.' + namespace + r'\.[a-z._]+)"', implementation))
    main = baseline("main").split("async fn dispatch(", 1)[1]
    seen.update(re.findall(r'if action == "([a-z._]+)"', main))
    if "audition" not in seen or "bili.broadcast.credentials" not in seen or "doubao.web.begin" not in seen:
        raise ValueError("baseline command scanner did not find known representative entry points")
    return seen


def assigned(path: Path) -> tuple[dict[str, str], list[str]]:
    mapping: dict[str, str] = {}
    rows: set[str] = set()
    errors: list[str] = []
    for line in path.read_text(encoding="utf-8").splitlines():
        if not re.match(r"^\| C[0-9]+\s*\|", line):
            continue
        cells = [v.strip() for v in line.strip().strip("|").split("|")]
        if len(cells) != 7:
            errors.append(f"bad column count: {cells[0]}")
            continue
        row = cells[0]
        if row in rows:
            errors.append(f"duplicate row {row}")
        rows.add(row)
        for command in re.findall(r"\x60([a-z._]+)\x60", cells[4]):
            if command in mapping:
                errors.append(f"{command}: both {mapping[command]} and {row}")
            mapping[command] = row
    return mapping, errors


def main() -> int:
    try:
        actual = commands()
        mapped, errors = assigned(ROOT / "docs" / "native-feature-matrix.md")
    except (OSError, IndexError, subprocess.CalledProcessError, ValueError) as error:
        print(f"Cannot check local baseline {BASE}: {error}", file=sys.stderr)
        return 2
    errors.extend(f"unclassified baseline command: {s}" for s in sorted(actual - mapped.keys()))
    errors.extend(f"unknown baseline command: {s}" for s in sorted(mapped.keys() - actual))
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"{len(actual)} legacy dispatch commands classified (static inventory only; NOT native UI parity).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
