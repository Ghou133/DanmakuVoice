"""Check workspace-test fixture capability, not application behavior.

Run with the same Windows token, temp directory and filesystem as cargo test:
  python -B scripts/qa_windows_symlink_preflight.py
If Python and Rust select different temp roots, specify the existing directory
used by the Rust fixture with --temp-parent; no user profile is required.

Exit 0: both link kinds were created and observed. 1: Win32 1314 at link
creation. 2: unsupported system or another error (including cleanup).
Never use this result to skip tests or convert a failing cargo run to green.
The probe requests no elevation, reveals no paths and changes no privileges.
"""

import argparse
import json
import os
from pathlib import Path
import stat
import sys
from tempfile import TemporaryDirectory


def error_result(error, stage):
    code = getattr(error, "winerror", None)
    return {
        "status": "privilege_not_held" if (stage == "create_link" and code == 1314) else "error",
        "stage": stage,
        "winerror": code,
        "errno": error.errno,
    }


def probe(root, kind, create_link):
    directory = kind == "directory"
    target = root / ("target-" + kind)
    link = root / ("link-" + kind)
    try:
        if directory:
            target.mkdir()
        else:
            target.touch(exist_ok=False)
    except OSError as error:
        return error_result(error, "create_target")
    try:
        # The Rust tests use absolute targets inside their temp directories.
        create_link(target, link, target_is_directory=directory)
    except OSError as error:
        return error_result(error, "create_link")
    try:
        # lstat observes the link itself; never traverse or modify its target.
        entry = link.lstat()
        correct_kind = stat.S_ISLNK(entry.st_mode)
        if os.name == "nt":
            correct_kind &= bool(entry.st_file_attributes & stat.FILE_ATTRIBUTE_DIRECTORY) == directory
        if not correct_kind:
            return {"status": "error", "stage": "verify_link_type"}
    except OSError as error:
        return error_result(error, "verify_link_type")
    return {"status": "available"}


def preflight(*, system=os.name, parent=None, create_link=os.symlink):
    result = {"schema": 1, "scope": "workspace_test_fixture_only", "links": {}}
    if system != "nt":
        result["status"] = "unsupported_system"
        return 2, result

    stage = "create_temp"
    try:
        # Nothing outside this newly-created, uniquely owned directory is probed.
        with TemporaryDirectory(prefix="danmaku-link-preflight-", dir=parent) as root:
            root_path = Path(root).absolute()
            for kind in ("file", "directory"):
                result["links"][kind] = probe(root_path, kind, create_link)
            stage = "cleanup"
    except OSError as error:
        result.update(error_result(error, stage))
        return 2, result

    statuses = {item["status"] for item in result["links"].values()}
    if "error" in statuses:
        result["status"] = "error"
        return 2, result
    if "privilege_not_held" in statuses:
        result["status"] = "privilege_not_held"
        return 1, result
    result["status"] = "prerequisites_available"
    return 0, result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--temp-parent", type=Path,
                        help="existing parent from the intended Rust test run")
    args = parser.parse_args()
    code, payload = preflight(parent=args.temp_parent)
    print(json.dumps(payload, sort_keys=True))
    sys.exit(code)
