"""Assemble a private GNU Windows x64 preview and corresponding-source ZIP.

Linux only; doesn't run the shipped Windows binaries, sign, install, or publish.
Windows System32, OpenGL drivers, and (for optional sign-in) Evergreen WebView2
Runtime are platform prerequisites, not redistributables in these archives.
"""
import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import struct
import subprocess
import tarfile
import tomllib
import zipfile

from qa_native_assets import inspect, read_source
from qa_native_licenses import (
    WEBVIEW2_LOADER_MEMBER,
    WEBVIEW2_SDK_VERSION,
    collect,
    filehash,
    webview2_materials,
)

TARGET = "x86_64-pc-windows-gnu"
APP = "danmakuvoice-native.exe"
AUTH = "danmakuvoice_doubao_auth_window.dll"
LOADER = "WebView2Loader.dll"
FFMPEG = "crates/desktop/embedded/ffmpeg.exe"
FFMPEG_RELEASE = "ffmpeg-9.0.2.tar.xz"
FFMPEG_SOURCE = "8c3850283eb25fa026482078a04051e0be17347b09ef81a0849bec15a96e002e"
FFMPEG_BINARY = "8fb7ecc11f4f7a441ae7075a81c984289250b166e78dedf51900bbeb1a96ef4d"
FFMPEG_KEY = "FCF986EA15E6E293A5644F10B4322F04D67658D8"
SYSTEM32 = set("""advapi32.dll api-ms-win-core-synch-l1-2-0.dll
api-ms-win-core-winrt-error-l1-1-0.dll api-ms-win-core-winrt-l1-1-0.dll
bcrypt.dll bcryptprimitives.dll combase.dll comctl32.dll comdlg32.dll crypt32.dll
dwmapi.dll dwrite.dll gdi32.dll imm32.dll kernel32.dll ktmw32.dll mmdevapi.dll
msvcrt.dll ntdll.dll ole32.dll oleaut32.dll opengl32.dll psapi.dll shell32.dll
shlwapi.dll uiautomationcore.dll user32.dll uxtheme.dll windowscodecs.dll ws2_32.dll""".split())


def capture(*cmd, cwd=None):
    return subprocess.check_output(cmd, cwd=cwd, text=True, encoding="utf-8")


def sha(blob):
    return hashlib.sha256(blob).hexdigest()


def require(ok, message):
    if not ok:
        raise ValueError(message)


def delayed_dlls(image, pe_offset, rva, size):
    if (rva, size) == (0, 0):
        return set()
    require(size > 0 and size <= 1024 and size % 32 == 0, "invalid delay import directory")
    optional = pe_offset + 24
    section_count = struct.unpack_from("<H", image, pe_offset + 6)[0]
    optional_size = struct.unpack_from("<H", image, pe_offset + 20)[0]
    sections = optional + optional_size
    require(1 <= section_count <= 96 and sections + 40 * section_count <= len(image),
            "invalid delay import section table")

    def offset(address, length):
        matches = []
        for i in range(section_count):
            virtual, address_base, raw, start = struct.unpack_from(
                "<IIII", image, sections + i * 40 + 8)
            within = address - address_base
            if 0 <= within and within + length <= min(virtual, raw) and start + within + length <= len(image):
                matches.append(start + within)
        require(len(matches) == 1, "invalid delay import address")
        return matches[0]

    imports = set()
    for i in range(0, size, 32):
        fields = struct.unpack_from("<8I", image, offset(rva + i, 32))
        if not any(fields):
            require(i + 32 == size, "early delay import terminator")
            return imports
        require(fields[0] == 1 and fields[1] != 0, "expected RVA-based delay import")
        name = bytearray()
        for index in range(64):
            b = image[offset(fields[1] + index, 1)]
            if not b:
                break
            name.append(b)
        require(re.fullmatch(rb"[a-z0-9_.-]+\.dll", name.lower()) and index < 63,
                "invalid delayed DLL name")
        dll = name.decode("ascii").lower()
        require(dll not in imports, "duplicate delayed DLL")
        imports.add(dll)
    raise ValueError("missing delay import terminator")


def pe(path, objdump, *, dll=False, gui=False, extra=(), allowed_delayed=()):
    image = path.read_bytes()
    require(64 <= len(image) <= 64 * 1024 * 1024 and image[:2] == b"MZ",
            "expected a bounded PE file")
    begin = struct.unpack_from("<I", image, 0x3c)[0]
    require(64 <= begin <= len(image) - 112 and image[begin:begin+6] == b"PE\x00\x00\x64\x86",
            "expected Windows x64 PE")
    flags = struct.unpack_from("<H", image, begin + 22)[0]
    magic = struct.unpack_from("<H", image, begin + 24)[0]
    sub = struct.unpack_from("<H", image, begin + 92)[0]
    require(magic == 0x20b and bool(flags & 0x2000) == dll and (not gui or sub == 2),
            "unexpected PE image type")
    table = capture(objdump, "-p", str(path))
    delay = re.findall(r"(?m)^Entry d ([0-9a-f]+) ([0-9a-f]+) Delay Import Directory", table)
    require(len(delay) == 1, "missing PE delay import table summary")
    delayed = delayed_dlls(image, begin, *(int(v, 16) for v in delay[0]))
    require(delayed == set(allowed_delayed) and delayed <= SYSTEM32, "unlisted delayed PE import")
    names = {m.lower() for m in re.findall(r"(?m)^\s*DLL Name:\s*(\S+)\s*$", table)}
    require(names and names <= SYSTEM32 | set(extra), "unlisted PE import")
    require(set(extra) <= names, "required sibling DLL is not imported")
    return image, {"sha256": sha(image), "bytes": len(image), "dll": dll, "subsystem": sub,
                   "imports": sorted(names), "delay_imports": sorted(delayed)}


def zip_write(path, files):
    require(not path.exists(), "archive already exists")
    safe = set()
    with zipfile.ZipFile(path, "x") as z:
        for name, blob in sorted(files.items()):
            parts = PurePosixPath(name).parts
            require(parts and not name.startswith("/") and ".." not in parts
                    and "\\" not in name and ":" not in name and name.casefold() not in safe,
                    "unsafe or duplicate archive name")
            safe.add(name.casefold())
            z.writestr(name, blob, compress_type=zipfile.ZIP_STORED if
                       name.endswith((".crate", ".xz", ".nupkg")) else zipfile.ZIP_DEFLATED)
    with zipfile.ZipFile(path) as z:
        require(z.testzip() is None and set(z.namelist()) == set(files), "invalid output ZIP")
        for name, blob in files.items():
            require(z.read(name) == blob, "output archive content mismatch")
    return filehash(path)


def bundled_crate_materials(repo, crates, reports):
    files = {}
    entries = {f"{a['name']}-{a['version']}.crate": a for a in
               tomllib.loads((repo/"Cargo.lock").read_text())["package"] if a.get("source")}
    sources = {}
    for name, row in entries.items():
        require(re.fullmatch(r"[\w.+-]+\.crate", name) and row["source"] ==
                "registry+https://github.com/rust-lang/crates.io-index", "unexpected registry source")
        original = crates / name
        require(original.is_file() and not original.is_symlink(), "missing original crate")
        blob = original.read_bytes()
        require(sha(blob) == row["checksum"], "Cargo.lock crate digest mismatch")
        sources["cargo-registry/" + name] = blob
    for report in reports:
        for row in report["packages"]:
            package = f"{row['name']}-{row['version']}"
            materials = row.get("notices", {}) | row.get("embedded_notice_member_sha256", {})
            if materials:
                with tarfile.open(crates/(package+".crate"), "r:gz") as t:
                    for name, digest in materials.items():
                        source = t.extractfile(package + "/" + name)
                        require(source is not None, "missing crate notice")
                        blob = source.read()
                        require(sha(blob) == digest, "crate notice digest mismatch")
                        files["licenses/crates/" + package + "/" + name] = blob
            for name, digest in row.get("supplements", {}).items():
                blob = (repo/"third-party/license-supplements"/name).read_bytes()
                require(sha(blob) == digest, "mismatching pinned supplemental notice")
                files["licenses/crates/" + package + "/pinned/" + name] = blob
    return files, sources


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--bin-dir", type=Path, required=True)
    p.add_argument("--crate-archives", type=Path, required=True)
    p.add_argument("--ffmpeg-source", type=Path, required=True)
    p.add_argument("--webview2-sdk", type=Path, required=True)
    p.add_argument("--source-checkpoint", type=Path, required=True)
    p.add_argument("--commit", required=True)
    p.add_argument("--output", type=Path, required=True, help="new directory outside repository")
    p.add_argument("--objdump", default="x86_64-w64-mingw32-objdump")
    args = p.parse_args()
    root = Path(__file__).resolve().parents[1]
    require(not args.output.resolve().is_relative_to(root), "output cannot be inside source tree")
    require(re.fullmatch(r"[0-9a-f]{40}", args.commit)
            and capture("git", "rev-parse", "HEAD", cwd=root).strip() == args.commit
            and not capture("git", "status", "--porcelain", cwd=root), "wrong or dirty source")
    require(not args.output.exists(), "output directory exists")
    with zipfile.ZipFile(args.source_checkpoint) as z:
        paths = capture("git", "ls-files", "-z", cwd=root).strip("\x00").split("\x00")
        require(z.comment.decode() == args.commit and len(paths) == len(set(paths))
                and sorted(paths) == sorted(n for n in z.namelist() if not n.endswith("/"))
                and all(z.read(n) == (root/n).read_bytes() for n in paths),
                "checkpoint files do not match committed source")
        sources = {n: z.read(n) for n in paths}
    common = dict(target=TARGET, crate_archives=args.crate_archives)
    reports = [collect(root/"Cargo.toml", "danmakuvoice-native", APP.removesuffix(".exe"), [], False, **common),
               collect(root/"Cargo.toml", "danmakuvoice-doubao-auth-window", AUTH.removesuffix(".dll"),
                       [], False, auth_dll=True, webview2_sdk=args.webview2_sdk, **common)]
    require(all(a["result"] == "inventory-complete" for a in reports), "license inventory unresolved")
    expected = next(r for r in reports[1]["packages"] if r["name"] == "webview2-com-sys")
    microsoft = webview2_materials(args.webview2_sdk, expected["microsoft_sdk"]["loader_sha256"])
    with zipfile.ZipFile(args.webview2_sdk) as z:
        loader, microsoft_license = z.read(WEBVIEW2_LOADER_MEMBER), z.read("LICENSE.txt")
    app, app_info = pe(args.bin_dir/APP, args.objdump, gui=True)
    auth, auth_info = pe(args.bin_dir/AUTH, args.objdump, dll=True, extra=(LOADER.lower(),))
    require(b"dv_doubao_window_v1" in auth, "missing native sign-in ABI")
    require(inspect(app, read_source(root, args.commit))["match"], "app font or tray bytes differ")
    ffmpeg, ffmpeg_info = pe(root/FFMPEG, args.objdump)
    require(sha(ffmpeg) == FFMPEG_BINARY and ffmpeg in app, "embedded FFmpeg differs")
    require(filehash(args.ffmpeg_source) == FFMPEG_SOURCE, "FFmpeg source digest mismatch")
    licenses, cargo_registry = bundled_crate_materials(root, args.crate_archives, reports)
    with tarfile.open(args.ffmpeg_source, "r:xz") as t:
        for name in ("COPYING.LGPLv2.1", "LICENSE.md"):
            blob = t.extractfile("ffmpeg-9.0.2/" + name).read()
            require(bool(blob), "missing FFmpeg license")
            licenses["licenses/ffmpeg/" + name] = blob
    for name in ("LICENSE", "NOTICE.md", "docs/FFMPEG.md", "crates/desktop/ui/fonts/OFL.txt",
                 "crates/desktop/ui/fonts/OFL-InstrumentSerif.txt", "crates/desktop/icons/ARTWORK.md"):
        licenses["licenses/project/" + name] = sources[name]
    licenses["licenses/microsoft-webview2/LICENSE.txt"] = microsoft_license
    args.output.mkdir()
    loader_path = args.output / LOADER
    loader_path.write_bytes(loader)
    try:
        _, loader_info = pe(loader_path, args.objdump, dll=True,
                            allowed_delayed=("advapi32.dll", "ole32.dll"))
    finally:
        loader_path.unlink()
    tag = args.commit[:7]
    src_name = f"DanmakuVoice-{tag}-GNU-Windows-x64-corresponding-source.zip"
    archive_name = f"DanmakuVoice-{tag}-GNU-Windows-x64-INTERNAL-PREVIEW.zip"
    src_hash = zip_write(args.output/src_name, sources | licenses | cargo_registry | {
        "ffmpeg/" + FFMPEG_RELEASE: args.ffmpeg_source.read_bytes(),
        "microsoft-webview2/Microsoft.Web.WebView2." + WEBVIEW2_SDK_VERSION + ".nupkg": args.webview2_sdk.read_bytes(),
    })
    meta = {"commit":args.commit, "target":TARGET, "rust":capture("rustc", "--version").strip(),
            "profile":"release", "features":"default", "scope":"internal-preview-not-release",
            "source": {"file":src_name, "sha256":src_hash},
            "binaries":{APP:app_info, AUTH:auth_info, LOADER:loader_info, "embedded-ffmpeg.exe":ffmpeg_info},
            "microsoft_webview2":microsoft, "ffmpeg_source_sha256":FFMPEG_SOURCE,
            "ffmpeg_expected_pgp_signer":FFMPEG_KEY,
            "not_verified":["Windows startup", "real DPAPI/IME/DPI/OBS/audio", "MSVC", "full offline rebuilt delivery"]}
    readme = f"""DanmakuVoice Windows x64 GNU INTERNAL PREVIEW / 仅限内部试用
提交 {args.commit}。它不是可正式发布的 MSVC 便携包。
解压到单独普通文件夹。用 Start-offline.cmd 打开临时离线档案，不导入现有配置，不运行真实账号或设备。
GUI/OpenGL 使用 Windows 系统和驱动。授权 DLL 和微软加载器在同目录，但可选登录窗仍依赖系统已安装的 Microsoft Edge WebView2 Evergreen Runtime；包不安装运行时，也不要在预览中连真实账号。
未实际启动这个 Windows 二进制；中文输入法、缩放、OBS 窗口采集和真实音频尚未验收。
配套对应源码：{src_name}
SHA-256：{src_hash}
源 ZIP 含同提交文件、锁定原始 crate、FFmpeg 官方源码、微软 SDK。Windows 构建工具和系统组件另备，不等于已完成空缓存重建。
"""
    preview = licenses | {APP:app, AUTH:auth, LOADER:loader, "README-INTERNAL.txt":readme.encode("utf-8-sig"),
                          "Start-offline.cmd":f'@echo off\r\nstart "" "%~dp0{APP}" --offline-engine\r\n'.encode(),
                          "BUILD-SOURCE.json":(json.dumps(meta, indent=2)+"\n").encode(),
                          "license-inventory.json":(json.dumps(reports, indent=2)+"\n").encode()}
    preview_hash = zip_write(args.output/archive_name, preview)
    (args.output/"SHA256SUMS.txt").write_text(f"{preview_hash}  {archive_name}\n{src_hash}  {src_name}\n")
    print(json.dumps({"commit":args.commit, "preview":preview_hash, "source":src_hash}, sort_keys=True))


if __name__ == "__main__":
    main()
