"""Static N71-G boundaries. No Cargo invocation, executable launch or network.

Optional frozen artifacts are read only. This source guard is not a security
proof, Rust argument test, or platform/receive acceptance.
"""
from __future__ import annotations

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import sys
import tomllib

LOGIN = "native-login-trial"
RECEIVE = "native-receive-trial"
QA = {"qa-fixtures", "qa-native-login"}
SHELL = "danmakuvoice-native"
CORE = "danmakuvoice-desktop-core"
WORKSPACE = Path(__file__).resolve().parents[1]
FROZEN = {
    "receive": ("0c6663f", 20_276_736, "228d0f96880191ae316ff74b3e33cf2b66ade2a3c47e35d7a2db06e2654fbb58"),
    "login": ("41d1eb0", 19_803_648, "452bcd4e248eeab0ff900148b4bbf06720f422dd3a365a6e5e17ca7ca3f9b0dc"),
}
API = {"NativeReceiveTrial", "NativeReceivePhase", "NativeReceiveView", "NativeReceiveError"}


def require(ok: bool, reason: str) -> None:
    if not ok:
        raise ValueError(reason)


@dataclass(frozen=True)
class Dependency:
    alias: str
    package: Path
    optional: bool
    defaults: bool
    features: tuple[str, ...]


class LocalFeatures:
    """Traverse local normal path dependencies; union target declarations."""
    def __init__(self, root: Path):
        self.root = root
        self.base = (root / "crates/native-shell/Cargo.toml").resolve()
        self.packages: dict[Path, tuple[str, dict, list[Dependency]]] = {}
        self.workspace_deps = self.read(root / "Cargo.toml")["workspace"].get("dependencies", {})
        self.load(self.base)

    def read(self, path: Path) -> dict:
        resolved = path.resolve()
        require(resolved.is_relative_to(self.root), f"Manifest escapes checkout: {path}")
        with resolved.open("rb") as manifest:
            return tomllib.load(manifest)

    def load(self, path: Path) -> None:
        if path in self.packages:
            return
        manifest = self.read(path)
        deps = []
        self.packages[path] = (manifest["package"]["name"], manifest.get("features", {}), deps)
        for table in [manifest, *manifest.get("target", {}).values()]:
            for alias, value in table.get("dependencies", {}).items():
                if not isinstance(value, dict):
                    continue
                path_base = path.parent
                if value.get("workspace"):
                    shared = self.workspace_deps[alias]
                    if not isinstance(shared, dict):
                        continue
                    value = {**shared, **value, "features": shared.get("features", []) + value.get("features", [])}
                    path_base = self.root
                if "path" in value:
                    child = (path_base / value["path"] / "Cargo.toml").resolve()
                    deps.append(Dependency(alias, child, value.get("optional", False),
                                           value.get("default-features", True), tuple(value.get("features", []))))
                    self.load(child)

    def closure(self, feature: str, start: Path | None = None) -> set[tuple[str, str]]:
        start = self.base if start is None else start
        enabled = {(start, "default"), (start, feature)}
        active = {start}
        selected: set[tuple[Path, str]] = set()
        while True:
            before = (len(enabled), len(active), len(selected))
            for path in tuple(active):
                _, features, deps = self.packages[path]
                names = {dep.alias for dep in deps}
                suppressed = {edge[4:] for edges in features.values() for edge in edges if edge.startswith("dep:")}
                for dep in deps:
                    if not dep.optional:
                        selected.add((path, dep.alias))
                for owner, name in tuple(enabled):
                    if owner != path:
                        continue
                    # Unshadowed implicit optional-dependency features are
                    # local selectors; the sensitive features are explicit.
                    if name not in features and name in names and name not in suppressed:
                        selected.add((path, name))
                    for edge in features.get(name, []):
                        if edge.startswith("dep:"):
                            selected.add((path, edge[4:]))
                        elif "/" in edge:
                            alias, child_feature = edge.split("/", 1)
                            weak = alias.endswith("?")
                            alias = alias.removesuffix("?")
                            if not weak:
                                selected.add((path, alias))
                            if (path, alias) in selected:
                                enabled.update((dep.package, child_feature) for dep in deps if dep.alias == alias)
                        else:
                            enabled.add((path, edge))
                for dep in deps:
                    if (path, dep.alias) in selected:
                        active.add(dep.package)
                        enabled.update((dep.package, flag) for flag in dep.features)
                        if dep.defaults:
                            enabled.add((dep.package, "default"))
            if before == (len(enabled), len(active), len(selected)):
                return {(self.packages[p][0], f) for p, f in enabled if p in active}

    def audit(self) -> None:
        paths = {}
        for package in (SHELL, CORE):
            matches = [(p, features) for p, (name, features, _) in self.packages.items() if name == package]
            require(len(matches) == 1 and {LOGIN, RECEIVE} <= matches[0][1].keys(),
                    f"Missing explicit trial feature declarations for {package}.")
            paths[package] = matches[0][0]
        modes = {mode: self.closure(mode) for mode in ("default", "qa-fixtures", LOGIN, RECEIVE)}
        require({(SHELL, "qa-fixtures"), (CORE, "qa-native-login")} <= modes["qa-fixtures"],
                "QA mode no longer reaches its own QA-only login facade.")
        core_receive = self.closure(RECEIVE, paths[CORE])
        require((CORE, LOGIN) in core_receive and not QA & {f for _, f in core_receive},
                "Desktop-core receive must independently imply only its login trial, not QA.")
        for mode in ("default", LOGIN, "qa-native-login"):
            require((CORE, RECEIVE) not in self.closure(mode, paths[CORE]),
                    f"Desktop-core {mode} unexpectedly activates {RECEIVE}.")
        for mode in ("default", "qa-fixtures", LOGIN):
            require(all(feature != RECEIVE for _, feature in modes[mode]),
                    f"{mode} unexpectedly activates {RECEIVE}.")
        for mode in ("default", "qa-fixtures"):
            require(all(feature != LOGIN for _, feature in modes[mode]),
                    f"{mode} unexpectedly activates {LOGIN}.")
        for mode in ("default", LOGIN, RECEIVE):
            require(not (QA & {feature for _, feature in modes[mode]}),
                    f"{mode} unexpectedly activates QA features.")
        require({(SHELL, LOGIN), (CORE, LOGIN)} <= modes[LOGIN], "Login-only mode no longer reaches the login facade.")
        require({(SHELL, RECEIVE), (CORE, RECEIVE), (SHELL, LOGIN), (CORE, LOGIN)} <= modes[RECEIVE],
                "Receive-only mode must reach both explicit receive and login trial features.")


# Mask comments/literals without changing source line numbers. This is a
# narrow source guard for these facades, not a general Rust API parser.
COMMENT_LITERAL = re.compile(
    r"""//[^\n]*|/\*[\s\S]*?\*/|(?:b|c)?r(?P<hash>#{0,255})"[\s\S]*?"(?P=hash)|"""
    r'''"(?:\\[\s\S]|[^"\\])*"|'(?:\\.|[^'\\\n])' '''
    .strip()
)
PUBLIC = re.compile(
    r"\bpub(?!\s*\()\s+(?:(?:async|unsafe|extern)\s+)*"
    r"(?P<kind>fn|use|type|mod|struct|enum|union|trait|const|static)\b"
)
FIELD = re.compile(r"\bpub(?!\s*\()\s+(?!(?:fn|use|type|mod|struct|enum|union|trait|const|static|async|unsafe|extern)\b)\w+")
SECRET = re.compile(
    r"\b(?:BiliSession|SecretSession|QrChallenge|QrPoll|sessdata|bili_jct|buvid3|refresh_token|"
    r"access_token|secret_payload|cookie_header|desktop_cookie_header|cookie|cookies|credentials)\b", re.I
)
BILI_REEXPORT = re.compile(r"\bbilibili\s*(?:(?:as\s+\w+\s*)?[;,}]|::\s*(?:\*|\{\s*\*))")
GATED_USE = re.compile(r'#\s*\[\s*cfg\s*\(\s*feature\s*=\s*"native-receive-trial"\s*\)\s*\]\s*pub\s+use\s+([^;]+);')
RAW_PAYLOAD = re.compile(r"\bVec\s*<\s*u8\s*>|&\s*\[\s*u8\s*\]|\bserde_json\s*::\s*Value\b")


def tail(source: str, pos: int, stops: str) -> int:
    """Find a top-level item separator, ignoring narrow Rust type nesting."""
    stack = []
    pairs = {"(": ")", "[": "]", "<": ">"}
    for i in range(pos, len(source)):
        c = source[i]
        if not stack and c in stops:
            return i
        if c in pairs:
            stack.append(pairs[c])
        elif stack and c == stack[-1] and not (c == ">" and source[i - 1:i] == "-"):
            stack.pop()
    return len(source)


def audit_facade(root: Path) -> None:
    paths = {
        "receive": "crates/desktop/src/native_receive_trial.rs",
        "login": "crates/desktop/src/native_login_trial.rs",
        "qr": "crates/desktop/src/native_bili_qr.rs",
        "public": "crates/desktop/src/lib.rs",
    }
    for role, label in paths.items():
        path = (root / label).resolve()
        require(path.is_relative_to(root), f"Facade escapes checkout: {label}")
        source = path.read_text(encoding="utf-8")
        masked = COMMENT_LITERAL.sub(lambda m: re.sub(r"[^\n]", " ", m.group()), source)
        exposures = []
        for item in PUBLIC.finditer(masked):
            kind = item["kind"]
            end = masked.find(";", item.end()) if kind == "use" else tail(masked, item.end(), "{;")
            if end < 0:
                end = len(masked)
            if kind == "enum" and masked[end:end+1] == "{":
                # Public enum variants implicitly expose their fields.
                depth = 1
                while depth and end + 1 < len(masked):
                    end += 1
                    depth += (masked[end] == "{") - (masked[end] == "}")
            header = masked[item.start():end]
            if kind == "struct" and "(" in header:
                # An opaque tuple struct may contain private session state.
                header = header.split("(", 1)[0]
            exposures.append((item.start(), header, kind))
        for item in FIELD.finditer(masked):
            exposures.append((item.start(), masked[item.start():tail(masked, item.end(), ",);={}")], "field"))
        for start, header, kind in exposures:
            leaked = SECRET.search(header) or (role == "receive" and RAW_PAYLOAD.search(header))
            if leaked or (kind == "use" and BILI_REEXPORT.search(header + ";")):
                line = masked.count("\n", 0, start) + 1
                raise ValueError(f"{label}:{line} exposes a raw session symbol or Bilibili module.")
        if role in {"qr", "public"}:
            exports = set(re.findall(r"\bNativeReceive\w+\b", " ".join(GATED_USE.findall(source))))
            require(API <= exports, f"{label} must explicitly feature-gate the four typed receive exports.")
        if role == "receive":
            names = {name for _, header, _ in exposures for name in re.findall(r"\bNativeReceive\w+\b", header)}
            require(API <= names, f"{label} missing the typed receive facade.")


def audit_frozen(mode: str, requested: Path) -> dict:
    path = requested / "DanmakuVoice-native-preview.exe" if requested.is_dir() else requested
    commit, size, digest = FROZEN[mode]
    require(path.stat().st_size == size, f"Frozen {mode} {commit} size changed.")
    with path.open("rb") as image:
        actual = hashlib.file_digest(image, "sha256").hexdigest()
    require(actual == digest, f"Frozen {mode} {commit} SHA-256 changed.")
    return {"source": commit, "sha256": actual, "bytes": size}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--workspace", type=Path, default=WORKSPACE)
    parser.add_argument("--receive-artifact", type=Path)
    parser.add_argument("--login-artifact", type=Path)
    args = parser.parse_args()
    try:
        root = args.workspace.resolve()
        LocalFeatures(root).audit()
        audit_facade(root)
        artifacts = {mode: audit_frozen(mode, path) for mode, path in
                     (("receive", args.receive_artifact), ("login", args.login_artifact)) if path is not None}
    except (OSError, ValueError, KeyError, TypeError) as error:
        print(f"Native receive static check failed: {error}", file=sys.stderr)
        return 1
    print(json.dumps({"passed": True, "sourceChecks": ["default/QA/login/receive feature graph",
                                                      "typed facade/public exports"],
                      "verifiedFrozenArtifacts": artifacts}, indent=2))
    return 0


if __name__ == "__main__":
    sys.exit(main())
