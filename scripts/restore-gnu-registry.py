"""Restore verified registry sources from a corresponding-source preview's cargo-registry/.

Doesn't invoke Cargo or access the network. Output must be a new directory.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import tarfile
import tomllib

REGISTRY = "registry+https://github.com/rust-lang/crates.io-index"


def unpack(archive, checksum, package_path):
    if not archive.is_file() or archive.is_symlink():
        raise ValueError("missing regular crate archive")
    with archive.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != checksum:
            raise ValueError("crate digest mismatch: " + archive.name)
        f.seek(0)
        hashes = {}
        paths = set()
        with tarfile.open(fileobj=f, mode="r|gz") as t:
            for m in t:
                name = PurePosixPath(m.name)
                if (not name.parts or name.is_absolute() or "\\" in m.name or ":" in m.name or ".." in name.parts
                    or name.parts[0] != package_path.name or not (m.isfile() or m.isdir())
                    or name in paths or str(name) != m.name.rstrip("/")):
                    raise ValueError("invalid crate member: " + archive.name)
                paths.add(name)
                if m.isfile():
                    relative = name.relative_to(package_path.name)
                    target = package_path / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    with target.open("xb") as out, t.extractfile(m) as source:
                        digest = hashlib.sha256()
                        while block := source.read(1024 * 1024):
                            out.write(block)
                            digest.update(block)
                    hashes[str(relative)] = digest.hexdigest()
        with (package_path/".cargo-checksum.json").open("x") as f:
            json.dump({"files": hashes, "package": checksum}, f, sort_keys=True)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--lock", type=Path, default=Path("Cargo.lock"))
    p.add_argument("--archives", type=Path, default=Path("cargo-registry"))
    p.add_argument("--vendor", type=Path, required=True)
    args = p.parse_args()
    lock = tomllib.loads(args.lock.read_text())
    inputs = []
    for row in lock["package"]:
        if "source" not in row:
            continue
        name = f"{row['name']}-{row['version']}"
        checksum = row.get("checksum", "")
        if row["source"] != REGISTRY or not re.fullmatch(r"[\w.+-]+", name) or not re.fullmatch(r"[0-9a-f]{64}", checksum):
            raise ValueError("unexpected locked source")
        inputs.append((name, checksum))
    if not inputs or len(inputs) != len({name for name, _ in inputs}):
        raise ValueError("missing or ambiguous locked registry sources")
    args.vendor.mkdir()
    for name, checksum in inputs:
        unpack(args.archives/(name + ".crate"), checksum, args.vendor/name)
    print(f"Verified and restored {len(inputs)} crates. Use a directory source replacement.")


if __name__ == "__main__":
    main()

