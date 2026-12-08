"""Read-only Windows MSIX identity gate. Does not unpack, install, sign, or run anything.

Exit 0: the expected identity, minimum version and declared EXE entry match.
Exit 1: a well-formed package did not match those requirements.
Exit 2: the input is malformed, outside this preflight's bounded scope, or unreadable.
None of these outcomes validates the EXE, signature, Store eligibility or an upgrade.
"""
from __future__ import annotations

import argparse
import json
import os
from pathlib import Path
import re
import stat
import struct
import sys
from xml.etree import ElementTree as ET
import zipfile


NS = "http://schemas.microsoft.com/appx/manifest/foundation/windows10"
ARCHITECTURES = frozenset({"x86", "x64", "arm", "arm64", "neutral"})
MANIFEST = "AppxManifest.xml"
MAX_PACKAGE = 512 * 1024 * 1024
MAX_DIRECTORY = 2 * 1024 * 1024
MAX_ENTRIES = 4096
MAX_PATH = 512
MAX_MANIFEST = 256 * 1024
EOCD = struct.Struct("<4s4H2LH")
EOCD_MAGIC = b"PK\x05\x06"
ZIP64_LOCATOR = struct.Struct("<4sLQL")
ZIP64_LOCATOR_MAGIC = b"PK\x06\x07"
ZIP64_EOCD = struct.Struct("<4sQ2H2L4Q")
ZIP64_EOCD_MAGIC = b"PK\x06\x06"
WINDOW = EOCD.size + 65535
VERSION = re.compile(r"[0-9]{1,5}(?:\.[0-9]{1,5}){3}\Z")
DEVICE = re.compile(r"(?:con|prn|aux|nul|(?:com|lpt)[1-9\u00b9\u00b2\u00b3])(?:\.|$)", re.I)
FORBIDDEN_PATH_CHAR = re.compile(r'[:*?"<>|\x00-\x1f\x7f]')
FORBIDDEN_XML_DECLARATION = re.compile(r"<!\s*(?:DOCTYPE|ENTITY)\b", re.I)


def package_version(value: str) -> tuple[int, ...]:
    if not VERSION.fullmatch(value):
        raise ValueError("version must be four 0–65535 numeric fields")
    parts = tuple(map(int, value.split(".")))
    if any(part > 65535 for part in parts):
        raise ValueError("version field exceeds 65535")
    return parts


def central_directory(stream) -> tuple[int, int]:
    size = os.fstat(stream.fileno()).st_size
    if size < EOCD.size or size > MAX_PACKAGE:
        raise ValueError("MSIX file size is outside the preflight bounds")
    start = max(0, size - WINDOW)
    stream.seek(start)
    tail = stream.read(WINDOW)
    offset = tail.rfind(EOCD_MAGIC)
    if offset < 0 or offset + EOCD.size > len(tail):
        raise ValueError("missing or truncated ZIP end record")
    _, disk, directory_disk, disk_entries, count, directory_size, directory_offset, comment = (
        EOCD.unpack_from(tail, offset)
    )
    if offset + EOCD.size + comment != len(tail):
        raise ValueError("invalid ZIP end record or unexpected trailing bytes")
    end = start + offset
    classic = (disk, directory_disk, disk_entries, count, directory_size, directory_offset)
    markers = (0xFFFF,) * 4 + (0xFFFFFFFF,) * 2
    # MakeAppx writes ZIP64 even for small MSIX packages. Accept only the
    # fixed, single-disk record layout and still apply the small bounds
    # before handing the archive to ZipFile.
    locator_offset = end - ZIP64_LOCATOR.size
    if locator_offset >= 0:
        stream.seek(locator_offset)
        locator = stream.read(ZIP64_LOCATOR.size)
    else:
        locator = b""
    if locator.startswith(ZIP64_LOCATOR_MAGIC):
        _, locator_disk, record_offset, total_disks = ZIP64_LOCATOR.unpack(locator)
        if locator_disk != 0 or total_disks != 1 or record_offset + ZIP64_EOCD.size != locator_offset:
            raise ValueError("invalid single-volume ZIP64 locator")
        stream.seek(record_offset)
        magic, length, _, _, disk, directory_disk, disk_entries, count, directory_size, directory_offset = (
            ZIP64_EOCD.unpack(stream.read(ZIP64_EOCD.size))
        )
        if magic != ZIP64_EOCD_MAGIC or length != ZIP64_EOCD.size - 12:
            raise ValueError("unsupported ZIP64 end record")
        actual = (disk, directory_disk, disk_entries, count, directory_size, directory_offset)
        if any(old != marker and old != value for old, marker, value in zip(classic, markers, actual)):
            raise ValueError("classic and ZIP64 end records disagree")
        end = record_offset
    elif any(old == marker for old, marker in zip(classic, markers)):
        raise ValueError("missing ZIP64 end records")
    if disk != 0 or directory_disk != 0 or disk_entries != count:
        raise ValueError("multi-disk archives are outside the preflight scope")
    if not 1 <= count <= MAX_ENTRIES or not 1 <= directory_size <= MAX_DIRECTORY:
        raise ValueError("ZIP member count or central-directory size exceeds bounds")
    if directory_offset + directory_size != end:
        raise ValueError("unsupported or inconsistent ZIP central-directory layout")
    return count, directory_offset


def member_key(name: str, directory: bool = False) -> str:
    if not name or len(name.encode("utf-8")) > MAX_PATH or "\\" in name:
        raise ValueError("empty, oversized or non-portable MSIX member path")
    if directory:
        name = name.removesuffix("/")
    parts = name.split("/")
    if any(
        piece in ("", ".", "..")
        or piece.endswith((".", " "))
        or FORBIDDEN_PATH_CHAR.search(piece)
        or DEVICE.match(piece)
        for piece in parts
    ):
        raise ValueError("unsafe or ambiguous Windows member path")
    return name.casefold()


def bounded_members(z: zipfile.ZipFile, expected_count: int, directory_offset: int):
    members = {}
    listed = z.infolist()
    if len(listed) != expected_count:
        raise ValueError("ZIP central-directory member count disagrees with its end record")
    for info in listed:
        if info.orig_filename != info.filename:
            raise ValueError("embedded NUL or rewritten member path")
        key = member_key(info.filename, info.is_dir())
        if key in members:
            raise ValueError("duplicate or case-colliding MSIX members")
        kind = stat.S_IFMT(info.external_attr >> 16) if info.create_system == 3 else 0
        if kind not in (0, stat.S_IFREG, stat.S_IFDIR) or info.external_attr & 0x400:
            raise ValueError("linked or special MSIX member")
        if kind == stat.S_IFDIR and not info.is_dir():
            raise ValueError("directory attributes do not match the member name")
        if info.flag_bits & 1:
            raise ValueError("encrypted MSIX members are outside the preflight scope")
        if not 0 <= info.header_offset < directory_offset or info.compress_size > directory_offset:
            raise ValueError("MSIX member points outside the data area")
        members[key] = info
    for key in members:
        parts = key.split("/")
        for n in range(1, len(parts)):
            ancestor = members.get("/".join(parts[:n]))
            if ancestor is not None and not ancestor.is_dir():
                raise ValueError("MSIX member is also used as a directory")
    return members


def one(parent: ET.Element, tag: str) -> ET.Element:
    nodes = parent.findall(f"{{{NS}}}{tag}")
    if len(nodes) != 1:
        raise ValueError(f"manifest must contain exactly one {tag}")
    return nodes[0]


def attribute(node: ET.Element, name: str, maximum: int = 256) -> str:
    value = node.get(name, "")
    if not value or value.strip() != value or len(value) > maximum:
        raise ValueError(f"missing or invalid manifest attribute: {name}")
    return value


def manifest_xml(z: zipfile.ZipFile, members) -> ET.Element:
    info = members.get(MANIFEST.casefold())
    if info is None or info.filename != MANIFEST or info.is_dir():
        raise ValueError("root AppxManifest.xml missing or ambiguously named (bundle unsupported)")
    if not 0 < info.file_size <= MAX_MANIFEST or info.compress_size > MAX_MANIFEST:
        raise ValueError("manifest exceeds the bounded read size")
    with z.open(info) as stream:
        data = stream.read(MAX_MANIFEST + 1)
    if len(data) != info.file_size or len(data) > MAX_MANIFEST:
        raise ValueError("manifest length does not match the ZIP index")
    encoding = "utf-16" if data.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    xml = data.decode(encoding)
    if "\0" in xml or FORBIDDEN_XML_DECLARATION.search(xml):
        raise ValueError("NUL, DTD and entity declarations are not allowed in the manifest")
    root = ET.fromstring(xml)
    if root.tag != f"{{{NS}}}Package":
        raise ValueError("unsupported manifest root or Windows namespace")
    return root


def inspect_package(path: Path) -> dict:
    # The same open regular file is used for size, metadata and bounded XML.
    # Do not extract any member or open/execute the declared payload.
    if not path.is_file():
        raise ValueError("MSIX input must be a regular file")
    with path.open("rb") as stream:
        if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
            raise ValueError("MSIX input must be a regular file")
        declared_count, directory_offset = central_directory(stream)
        with zipfile.ZipFile(stream, "r") as z:
            members = bounded_members(z, declared_count, directory_offset)
            root = manifest_xml(z, members)
            ident = one(root, "Identity")
            info = {
                "name": attribute(ident, "Name"),
                "publisher": attribute(ident, "Publisher"),
                "architecture": attribute(ident, "ProcessorArchitecture"),
                "version": attribute(ident, "Version", 23),
            }
            package_version(info["version"])
            if info["architecture"] not in ARCHITECTURES:
                raise ValueError("unsupported manifest ProcessorArchitecture")
            applications = {}
            seen_ids = set()
            for app in one(root, "Applications").findall(f"{{{NS}}}Application"):
                app_id = attribute(app, "Id")
                if app_id.casefold() in seen_ids:
                    raise ValueError("ambiguous duplicate application IDs")
                seen_ids.add(app_id.casefold())
                declared = attribute(app, "Executable", MAX_PATH)
                key = member_key(declared.replace("\\", "/"))
                if not key.endswith(".exe"):
                    raise ValueError("application executable must name an .exe member")
                payload = members.get(key)
                present = payload is not None and not payload.is_dir()
                applications[app_id] = {
                    "declared_executable": declared,
                    "payload_entry_present": present,
                    "payload_entry": payload.filename if present else None,
                    "payload_entry_bytes": payload.file_size if present else None,
                }
            if not applications:
                raise ValueError("manifest declares no executable Application")
            return {"identity": info, "applications": applications, "zip_members": len(members)}


def preflight(path: Path, *, name: str, publisher: str, application_id: str,
              architecture: str, minimum_version: str) -> dict:
    baseline = package_version(minimum_version)
    actual = inspect_package(path)
    ident = actual["identity"]
    version = package_version(ident["version"])
    version_order = "newer" if version > baseline else "same" if version == baseline else "older"
    app = actual["applications"].get(application_id)
    payload_present = app is not None and app["payload_entry_present"]
    checks = {
        "name_matches": ident["name"] == name,
        "publisher_matches": ident["publisher"] == publisher,
        "application_id_present": app is not None,
        "architecture_matches": ident["architecture"] == architecture,
        "version_does_not_regress": version >= baseline,
        "declared_executable_is_present_and_nonempty": (
            payload_present and app["payload_entry_bytes"] > 0
        ),
    }
    return {
        "schema": 1, "scope": "read-only Windows MSIX header/manifest and ZIP entry preflight",
        **actual,
        "expected": {
            "name": name, "publisher": publisher, "application_id": application_id,
            "architecture": architecture, "minimum_version": minimum_version,
        },
        "version_order": version_order,
        "checks": checks,
        "result": "pass" if all(checks.values()) else "mismatch",
        "actual_upgrade_verified": False,
        "not_verified": [
            "PE validity or actual payload architecture", "MSIX block map or signature",
            "package registration, installation or upgrade", "roll back or user state migration",
            "Store eligibility",
        ],
    }


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("msix", type=Path)
    parser.add_argument("--expected-name", required=True)
    parser.add_argument("--expected-publisher", required=True)
    parser.add_argument("--expected-application-id", required=True)
    parser.add_argument("--expected-architecture", choices=sorted(ARCHITECTURES), default="x64")
    parser.add_argument("--minimum-version", required=True, help="four-part baseline, e.g. 1.3.5.0")
    args = parser.parse_args(argv)
    try:
        report = preflight(
            args.msix, name=args.expected_name, publisher=args.expected_publisher,
            application_id=args.expected_application_id, architecture=args.expected_architecture,
            minimum_version=args.minimum_version,
        )
    except (UnicodeError, OSError, ValueError, ET.ParseError, zipfile.BadZipFile,
            RuntimeError, NotImplementedError, OverflowError, struct.error) as error:
        # Library OS errors may contain full working-directory/owner paths;
        # report only the error class for those failures.
        why = str(error) if type(error) is ValueError else type(error).__name__
        print(json.dumps({"result": "inconclusive", "error": why}))
        return 2
    print(json.dumps(report, indent=2))
    return int(report["result"] != "pass")


if __name__ == "__main__":
    sys.exit(main())
