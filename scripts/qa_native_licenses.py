"""Offline inventory of Windows candidate source archives and notice materials.

Inspects original locked registry archives in place, without extraction or downloads.
Exit 1: unresolved materials; 2: inconclusive. Exit 0 is inventory-only, not legal
approval or a binary/source correspondence check.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import sys
import tarfile
import tomllib
import zipfile

from qa_native_graph import PACKAGE_ROW, TARGET, TARGETS, Inconclusive, cargo, check

NOTICE = re.compile(r"^(?:licenses?|licences?|copying|notices?|attributions?|authors|patents|copyright|credits|unlicense|druid_license)(?:[._-].*)?$", re.I)
ROOT_LICENSE = re.compile(r"^(?:licen[sc]e|copying|unlicense|druid_license)(?:[._-].*)?$", re.I)
EP_FONTS = {"fonts/Hack-Regular.txt": "fonts/Hack-Regular.ttf", "fonts/OFL.txt": "fonts/NotoEmoji-Regular.ttf",
            "fonts/UFL.txt": "fonts/Ubuntu-Light.ttf", "fonts/emoji-icon-font-mit-license.txt": "fonts/emoji-icon-font.ttf"}
APP_FONTS = {"DanmakuVoiceSerifSC-Medium.woff2": "OFL.txt", "DanmakuVoiceSerifSC-Bold.woff2": "OFL.txt",
             "DanmakuVoiceSerifSC-Black.woff2": "OFL.txt", "InstrumentSerif-Regular.woff2": "OFL-InstrumentSerif.txt",
             "InstrumentSerif-Italic.woff2": "OFL-InstrumentSerif.txt"}

# Exact notices carried in source headers or input data rather than standalone
# upstream license files. Checking these members does not fill a missing
# root license/NOTICE or clear third-party obligations for generated bindings.
APACHE_LINK = b"http://www.apache.org/licenses/LICENSE-2.0"
PERMISSION_NOTICE = b"Permission is hereby granted"
ANGLE_NOTICE = b"BSD-style license"
EMBEDDED_NOTICES = {
    ("accesskit", "0.24.1"): {"src/lib.rs": (b"LICENSE-APACHE", b"LICENSE-MIT", b"LICENSE.chromium")},
    ("accesskit_consumer", "0.35.0"): {"src/lib.rs": (b"LICENSE-APACHE", b"LICENSE-MIT")},
    ("accesskit_windows", "0.32.1"): {"src/lib.rs": (b"LICENSE-APACHE", b"LICENSE-MIT")},
    ("accesskit_winit", "0.32.2"): {"src/lib.rs": (b"LICENSE-APACHE",)},
    ("gl_generator", "0.14.0"): {"lib.rs": (APACHE_LINK,), "registry/mod.rs": (APACHE_LINK,)},
    ("khronos_api", "3.1.0"): {
        "src/lib.rs": (APACHE_LINK,),
        "api/xml/gl.xml": (APACHE_LINK,),
        "api/xml/glx.xml": (APACHE_LINK,),
        "api/xml/wgl.xml": (APACHE_LINK,),
        "api_egl/api/egl.xml": (PERMISSION_NOTICE,),
        "api_angle/scripts/egl_angle_ext.xml": (ANGLE_NOTICE, b"LICENSE file"),
        "api_angle/scripts/gl_angle_ext.xml": (ANGLE_NOTICE, b"LICENSE file"),
        "api_webgl/specs/latest/1.0/webgl.idl": (PERMISSION_NOTICE,),
        "api_webgl/specs/latest/2.0/webgl2.idl": (PERMISSION_NOTICE,),
    },
}


WEBVIEW2_SDK_VERSION = "1.0.3800.47"
WEBVIEW2_SDK_URL = (
    "https://api.nuget.org/v3-flatcontainer/microsoft.web.webview2/1.0.3800.47/"
    "microsoft.web.webview2.1.0.3800.47.nupkg"
)
WEBVIEW2_SDK_SHA256 = "56c9f26bdd07916a2d1949fb58a5c7e434dfa1173577dca879206050c4e718db"
WEBVIEW2_LICENSE_SHA256 = "0af8f1b807512aae39c2ac1aa4d0cae65cabecb6fd554b8439a5162a0d6eca55"
WEBVIEW2_LOADER_MEMBER = "runtimes/win-x64/native/WebView2Loader.dll"


def webview2_materials(sdk, expected_loader_hash):
    if not expected_loader_hash:
        raise ValueError("locked WebView2 Loader absent")
    if filehash(sdk) != WEBVIEW2_SDK_SHA256:
        raise ValueError("pinned Microsoft NuGet SDK digest mismatch")
    try:
        with zipfile.ZipFile(sdk) as archive:
            license_hash = hashlib.sha256(archive.read("LICENSE.txt")).hexdigest()
            loader_hash = hashlib.sha256(archive.read(WEBVIEW2_LOADER_MEMBER)).hexdigest()
    except (KeyError, zipfile.BadZipFile):
        raise ValueError("Microsoft NuGet SDK materials missing") from None
    if loader_hash != expected_loader_hash or license_hash != WEBVIEW2_LICENSE_SHA256:
        raise ValueError("Microsoft WebView2 SDK license or loader does not match pinned inputs")
    return {"sdk_version": WEBVIEW2_SDK_VERSION, "sdk_url": WEBVIEW2_SDK_URL,
            "sdk_sha256": WEBVIEW2_SDK_SHA256, "loader_sha256": loader_hash,
            "license_sha256": license_hash, "runtime_included": False}


def filehash(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def scan(archive, package, version, checksum, declared_file=None, *, payloads=None):
    prefix = f"{package}-{version}/"
    if not re.fullmatch(r"[0-9a-f]{64}", checksum or "") or filehash(archive) != checksum:
        raise ValueError("locked archive digest mismatch")
    notices, extras, seen = {}, {}, set()
    required_notices = EMBEDDED_NOTICES.get((package, version), {})
    root_license = False
    vcs = None
    with tarfile.open(archive, "r|gz") as tar:
        for m in tar:
            if not m.isfile():
                continue
            if not m.name.startswith(prefix):
                raise ValueError("archive root differs from locked identity")
            name = m.name[len(prefix):]
            path = PurePosixPath(name)
            if name in seen or any(v in ("", ".", "..") for v in name.split("/")) or "\\" in name or ":" in name:
                raise ValueError("unexpected archive member name")
            seen.add(name)
            if payloads is not None and (path.suffix.lower() in {".ttf", ".otf", ".woff", ".woff2", ".ttc"}
                                         or (package == "webview2-com-sys" and name.startswith("x64/"))):
                payloads[name] = hashlib.file_digest(tar.extractfile(m), "sha256").hexdigest()
            if name == ".cargo_vcs_info.json":
                vcs = json.load(tar.extractfile(m)).get("git", {}).get("sha1")
            if ("/" not in name and ROOT_LICENSE.fullmatch(name)) or name == declared_file:
                root_license = True
            if NOTICE.fullmatch(path.name) or name == declared_file or (package == "epaint_default_fonts" and name in EP_FONTS):
                if m.size == 0:
                    raise ValueError("empty license or notice")
                notices[name] = hashlib.file_digest(tar.extractfile(m), "sha256").hexdigest()
            if package == "epaint_default_fonts" and name in EP_FONTS.values() and m.size > 0:
                extras[name] = (payloads or {}).get(name) or hashlib.file_digest(tar.extractfile(m), "sha256").hexdigest()
            if name in required_notices:
                # The locked identity is checked before reading; bound the
                # additional in-memory read even for malformed test archives.
                if not 0 < m.size <= 8 * 1024 * 1024:
                    raise ValueError(f"invalid embedded notice member size: {name}")
                data = tar.extractfile(m).read()
                if not all(marker in data for marker in required_notices[name]):
                    raise ValueError(f"embedded notice content mismatch: {name}")
                extras[name] = hashlib.sha256(data).hexdigest()
    problems = [f"missing embedded notice member {name}" for name in sorted(required_notices.keys() - extras)]
    if package == "epaint_default_fonts":
        problems.extend(f"missing archive member {name}" for name in sorted((set(EP_FONTS) - notices.keys()) | (set(EP_FONTS.values()) - extras.keys())))
    return notices, root_license, vcs, problems, extras


def app_materials(root):
    rows = {}
    for path in ("LICENSE", "NOTICE.md", "crates/desktop/icons/ARTWORK.md",
                 *(f"crates/desktop/ui/fonts/{name}" for name in sorted(set(APP_FONTS) | set(APP_FONTS.values())))):
        p = root / path
        if not p.is_file() or p.stat().st_size == 0:
            raise Inconclusive("missing first-party material: " + path)
        if path.endswith("woff2") and not p.read_bytes().startswith(b"wOF2"):
            raise Inconclusive("invalid project font: " + path)
        if "/OFL" in path and b"SIL OPEN FONT LICENSE" not in p.read_bytes().upper():
            raise Inconclusive("missing OFL text: " + path)
        rows[path] = filehash(p)
    return rows


def request_material(package):
    # Missing upstream files are requirements, NOT downloads, links endorsed
    # by the audit, or substitutions with similarly named texts.
    if package == "accesskit":
        return "Source cites repo LICENSE-APACHE / LICENSE-MIT and additional BSD-style LICENSE.chromium. Recover the selected license and referenced Chromium terms at archive_vcs_revision, check notices."
    if package.startswith("accesskit_"):
        return "Recover selected upstream project license at archive_vcs_revision; accesskit_winit declares Apache-only. Preserve notices."
    if package in {"ecolor", "eframe", "egui", "egui-winit", "egui_glow", "emath", "epaint", "epaint_default_fonts"}:
        return "Recover byte-exact applicable egui project license(s) and notices at the recorded revision. Bundled font licenses do not cover the Rust library."
    if package == "khronos_api":
        return "Recover applicable gl-rs license at this revision; retain Khronos registry and ANGLE XML code/header credits and review their referenced upstream licenses."
    if package == "gl_generator":
        return "Recover applicable gl-rs root license/notice at this revision; generated-code notices also need human review."
    return "Recover applicable upstream project license and notices at archive_vcs_revision; do not assume another crate's generic text is the project license."


def collect(manifest, package, binary, features, no_default, *, auth_dll=False, target=TARGET, crate_archives=None, webview2_sdk=None):
    if webview2_sdk is not None and not auth_dll:
        raise Inconclusive("WebView2 SDK applies only to the separate sign-in DLL")
    gate = check(manifest, package, binary, features, no_default, auth_dll=auth_dll, target=target)
    manifest = Path(manifest).resolve()
    opts = ["--locked", "--offline", "--manifest-path", str(manifest)]
    feat = ["--no-default-features"] if no_default else []
    for feature in features:
        feat += ["--features", feature]
    members = json.loads(cargo(["metadata", *opts, "--no-deps", "--format-version=1"], manifest.parent))
    pkg_manifest = next(p["manifest_path"] for p in members["packages"] if p["name"] == package)
    root = Path(members["workspace_root"])
    if crate_archives is not None:
        crate_archives = Path(crate_archives).resolve(strict=True)
        if not crate_archives.is_dir():
            raise Inconclusive("expected a directory of original locked crate archives")
    lock_digest = filehash(root/"Cargo.lock")
    meta = json.loads(cargo(["metadata", "--manifest-path", pkg_manifest, "--locked", "--offline",
                             "--format-version=1", "--filter-platform", target, *feat], manifest.parent))
    raw = cargo(["tree", *opts, "--target", target, "--package", package, "--edges", "normal,build",
                 "--prefix", "none", "--format", "{p}", "--color", "never", *feat], manifest.parent)
    selected = set()
    for line in raw.splitlines():
        hit = PACKAGE_ROW.fullmatch(line)
        if not hit:
            raise Inconclusive("unexpected cargo tree format")
        selected.add(hit.groups())
    if not selected or not any(name == package for name, version in selected):
        raise Inconclusive("missing inventory root")
    locked = {(p["name"], p["version"], p.get("source")): p for p in tomllib.loads((root/"Cargo.lock").read_text(encoding="utf-8"))["package"]}
    supplements = json.loads((root/"third-party/license-supplements/manifest.json").read_text(encoding="utf-8-sig"))
    sup = {(s["package"],s["version"]):s for s in supplements["entries"]}
    rows, blockers = [], []
    for name, version in sorted(selected):
        candidates = [p for p in meta["packages"] if (p["name"],p["version"]) == (name,version)]
        if len(candidates) != 1:
            raise Inconclusive(f"unresolved/ambiguous package identity: {name} {version}")
        p = candidates[0]
        row = {"name":name, "version":version, "declared_license":p.get("license")}
        rows.append(row)
        if p["source"] is None:
            local = Path(p["manifest_path"]).resolve()
            if local.is_relative_to(root):
                row["workspace_source"] = local.relative_to(root).as_posix()
            else:
                blockers.append(f"{name} {version}: external path dependency")
            continue
        reasons = []
        try:
            if p["source"] != "registry+https://github.com/rust-lang/crates.io-index":
                raise ValueError("unsupported source; audit separately")
            if crate_archives is None:
                installed = Path(p["manifest_path"]).parent
                if installed.parent.parent.name != "src" or installed.name != f"{name}-{version}":
                    raise ValueError("standard Cargo archive cache unavailable")
                crate = installed.parents[2]/"cache"/installed.parent.name/(installed.name + ".crate")
            else:
                # Source-replacement vendors an unpacked tree. Don't infer or
                # trust its content as the registry-signed archive.
                crate = crate_archives / f"{name}-{version}.crate"
                if crate.is_symlink() or not crate.is_file():
                    raise ValueError("original locked crate archive unavailable")
            checksum = locked[(name, version, p["source"])]["checksum"]
            payloads = {} if auth_dll else None
            notices, has_license, vcs, reasons, extra_hashes = scan(crate, name, version, checksum, p.get("license_file"), payloads=payloads)
            if payloads:
                row["archive_payload_sha256"] = payloads
            if auth_dll and name == "webview2-com-sys":
                if webview2_sdk is None:
                    reasons.append("Microsoft WebView2 Loader SDK redistribution materials not verified by the Rust binding license")
                else:
                    row["microsoft_sdk"] = webview2_materials(webview2_sdk, payloads.get("x64/WebView2Loader.dll"))
            row.update(archive_sha256=checksum, notices=notices,
                       upstream_repository=p.get("repository"), archive_vcs_revision=vcs)
            if name == "epaint_default_fonts":
                row["bundled_font_licenses"] = EP_FONTS.copy()
                row["bundled_font_sha256"] = extra_hashes
            if (name, version) in EMBEDDED_NOTICES:
                row["embedded_notice_member_sha256"] = extra_hashes
            if not p.get("license") and not p.get("license_file"):
                reasons.append("no declared license or license-file")
            if not has_license:
                s = sup.get((name,version))
                if not s:
                    reasons.append("no root license, declared license-file or pinned supplement; investigate crate source")
                    row["material_request"] = request_material(name)
                    row["impact"] = "candidate publication material unresolved; archive itself is present and verified"
                else:
                    if not vcs or s["crateVcsSha1"] != vcs or not s["files"]:
                        raise ValueError("supplement has no verified matching source")
                    if s["sourceRelation"] not in ("exact-crate-vcs","canonical-license-text","later-upstream-license-crate-declares-MIT"):
                        raise ValueError("unknown supplement source relation")
                    if s["selectedLicense"] not in re.findall(r"[A-Za-z0-9.-]+",p.get("license") or ""):
                        raise ValueError("supplement license differs from crate declaration")
                    row["supplements"] = {}
                    row["supplement_relation"] = s["sourceRelation"]
                    for f in s["files"]:
                        if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+",f["path"]) or ".." in f["path"].split("/"):
                            raise ValueError("invalid supplement member")
                        if s["sourceRelation"] == "exact-crate-vcs" and vcs not in f["sourceUrl"]:
                            raise ValueError("supplement URL does not identify crate revision")
                        path = root/"third-party/license-supplements"/f["path"]
                        digest = filehash(path)
                        if digest.lower() != f["sha256"].lower():
                            raise ValueError("supplement digest mismatch")
                        row["supplements"][f["path"]] = digest
        except (OSError, tarfile.TarError, ValueError, KeyError) as exc:
            # Avoid writing user paths (e.g. the local cache location) to a report.
            reasons.append(str(exc) if type(exc) is ValueError else type(exc).__name__)
        blockers.extend(f"{name} {version}: {s}" for s in reasons)
    if filehash(root/"Cargo.lock") != lock_digest:
        raise Inconclusive("Cargo.lock changed during inventory")
    identity = {"scope": "on-demand-auth-dll-local-inputs", "dll": binary + ".dll"} if auth_dll else {
        "scope": "local-input-inventory-only", "binary": binary}
    return {"schema":1, **identity, "package":package,"target":target,
            "features":list(features),"default_features":not no_default,"dependency_gate":gate,
            "cargo_lock_sha256":lock_digest, "project_materials":app_materials(root) if not auth_dll else
            {name: filehash(root/name) for name in ("LICENSE", "NOTICE.md")},
            "packages":rows, "blockers":blockers, "not_verified":["distribution bundle pairing","offline rebuild from delivered archives","legal review","MSIX"],
            "result":"blocked" if blockers or gate["blocked"] else "inventory-complete"}


def main():
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--target", default=TARGET, choices=TARGETS)
    ap.add_argument("--crate-archives", type=Path, help="directory of original, lockfile-verified .crate archives")
    ap.add_argument("--manifest-path", default="Cargo.toml")
    ap.add_argument("--package")
    ap.add_argument("--bin")
    ap.add_argument("--webview2-sdk", type=Path, help="pinned Microsoft.Web.WebView2 SDK NuGet package (auth DLL only)")
    ap.add_argument("--auth-dll", action="store_true", help="inventory only the separately loaded Doubao auth cdylib")
    ap.add_argument("--features",action="append",default=[])
    ap.add_argument("--no-default-features",action="store_true")
    ap.add_argument("--output",type=Path, help="new report file; never overwrite (default: stdout)")
    args = ap.parse_args()
    try:
        if args.auth_dll and (args.package or args.bin):
            ap.error("--auth-dll selects its own package and cdylib")
        package = "danmakuvoice-doubao-auth-window" if args.auth_dll else args.package or "danmakuvoice-native"
        binary = "danmakuvoice_doubao_auth_window" if args.auth_dll else args.bin or "danmakuvoice-native"
        report = collect(args.manifest_path, package, binary, args.features, args.no_default_features,
                         auth_dll=args.auth_dll, target=args.target, crate_archives=args.crate_archives,
                         webview2_sdk=args.webview2_sdk)
        data = json.dumps(report, ensure_ascii=True, indent=2)+"\n"
        if args.output:
            with args.output.open("x",encoding="utf-8",newline="\n") as f:
                f.write(data)
            print(f"{len(report['packages'])} packages, {len(report['blockers'])} material blockers. {report['result']}")
        else:
            sys.stdout.write(data)
        return 1 if report["result"] == "blocked" else 0
    except (OSError, ValueError, TypeError, KeyError, tarfile.TarError) as exc:
        print("Inconclusive:", str(exc) if isinstance(exc,Inconclusive) else type(exc).__name__, file=sys.stderr)
        return 2


if __name__ == "__main__":
    sys.exit(main())
