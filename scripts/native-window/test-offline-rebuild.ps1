#requires -Version 7.4
<#
.SYNOPSIS
Rebuild a trusted, committed NativePreview source ZIP on a prepared Windows x64 host.
.DESCRIPTION
Requires Python 3.11+, the pinned MSVC Rust toolchain, VS C++ Build Tools,
Windows SDK and DirectWrite with WOFF2 support. Run from a short, new local
path with ample free space. No credentials, install, UI launch or network step.
The source's build scripts execute locally. Check the distributor's SHA-256
with -SourceSha256, particularly when a local Git tree is unavailable.
-ComparePackage accepts the ordinary preview directory or its portable ZIP.
A binary difference is reported separately from build and runtime audit errors.
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$SourceZip,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{40}$')][string]$Commit,
    [Parameter(Mandatory)][string]$OutputDirectory,
    [Alias('ZipSha256')][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$SourceSha256,
    [string]$ComparePackage
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or [Runtime.InteropServices.RuntimeInformation]::OSArchitecture -ne 'X64') {
    throw 'Use Windows x64 and PowerShell 7.4+.'
}
$source = (Resolve-Path -LiteralPath $SourceZip).ProviderPath
$destination = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$compare = if ($ComparePackage) { (Resolve-Path -LiteralPath $ComparePackage).ProviderPath } else { '-' }
if (Test-Path -LiteralPath $destination) { throw 'Use a new output directory.' }
if ($destination.IndexOfAny([char[]]'[]') -ge 0) { throw 'Avoid PowerShell wildcards in the staging path.' }
$pin = if ($SourceSha256) { $SourceSha256.ToLowerInvariant() } else { '-' }
$tools = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).ProviderPath
$python = Get-Command python.exe -CommandType Application -ErrorAction Stop | Select-Object -First 1 -ExpandProperty Source
$pwsh = Join-Path $PSHOME 'pwsh.exe'

# Use the verifier modules beside this script for bounded ZIP reads and static
# PE checks. Only the archive supplies sources, Cargo packages and build entry.
$driver = @'
import hashlib, json, os, platform, shutil, stat, subprocess, sys, time, traceback, zipfile
from pathlib import Path
from types import SimpleNamespace

if sys.version_info < (3, 11):
    raise SystemExit('Python 3.11+ is required for tomllib and file_digest')
tools, source, commit, work, pin, compare, pwsh = sys.argv[1:]
tools, source, work = Path(tools), Path(source), Path(work)
work.mkdir(parents=True, exist_ok=False)
report_file, log_file = work / 'offline-rebuild.json', work / 'build.log'
repo = tools.parent
git = (repo / '.git').exists()
started = time.monotonic()
report = {'schema': 1, 'commit': commit, 'result': 'failed', 'stage': 'preflight',
          'git_reference_available': git, 'source_sha256_supplied': pin != '-',
          'host': platform.platform(), 'python': platform.python_version(),
          'log': log_file.name, 'application_launched': False}

def require(ok, message):
    if not ok:
        raise ValueError(message)

def sha(path):
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()

def phase(name):
    report['stage'] = name
    print(name, flush=True)
    with log_file.open('a', encoding='utf-8') as logfile:
        print('\n== ' + name + ' ==', file=logfile)

def extract(path, destination, prefix=None):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and not info.st_file_attributes & 0x400,
            'Expected a regular local ZIP')
    destination.mkdir()
    with path.open('rb') as stream:
        count, offset = q.central_directory(stream)
        with zipfile.ZipFile(stream) as archive:
            items = list(q.bounded_members(archive, count, offset).values())
            require(sum(item.file_size for item in items) <= q.MAX_TOTAL, 'Oversized ZIP contents')
            for item in items:
                if prefix is not None:
                    require(not item.is_dir() and item.filename.startswith(prefix),
                            'Unexpected source root or directory entry')
                if item.is_dir():
                    continue
                target = destination / item.filename
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.open(item) as src, target.open('xb') as dst:
                    shutil.copyfileobj(src, dst, 1024 * 1024)
                require(target.stat().st_size == item.file_size, 'Incomplete ZIP member')
    return len(items)

def source_materials(root):
    names = {p.relative_to(root).as_posix() for p in root.rglob('*') if p.is_file()}
    required = q.REQUIRED | q.GENERATED | {'rust-toolchain.toml', 'crates/native-shell/build.rs'}
    require(required <= names and all((root / name).stat().st_size for name in required),
            'Missing source, license material or build script')
    provenance = (root / q.COMMIT_FILE).read_text('utf-8-sig').splitlines()
    claims = [line for line in provenance if line.startswith('DanmakuVoice source commit:')]
    require(claims == [f'DanmakuVoice source commit: {commit}'] and claims == provenance[:1]
            and not any(line.startswith(('Development snapshot:', 'Working-tree snapshot SHA-256:'))
                        for line in provenance), 'Expected a single committed source identity')
    lock = root / 'Cargo.lock'
    locked = q.lock_index(lock.read_bytes())
    index = (root / q.BUILD_INDEX).read_bytes()
    native = q.json_members(index)
    roots = ['danmakuvoice-native', 'danmakuvoice-doubao-auth-window']
    require(native.get('roots') == roots and native.get('features') == 'default'
            and native.get('target') == runtime.TARGET, 'Expected a NativePreview dependency index')
    build_count = q.check_crate_index(index, locked, complete=False)
    q.check_crate_index((root / q.RESOLVER_INDEX).read_bytes(), locked, complete=True)
    crates = {q.RUST + 'crate-archives/' + name for name in locked}
    require(crates <= names, 'Missing locked crates')
    for name in names - crates - q.GENERATED:
        require(not q.PRIVATE.search(name) and
                (name in q.ROOT_FILES or name.startswith((*q.PREFIXES, q.SUPPLEMENTS))),
                'Unexpected source file: ' + name)
    materials = {**q.DECODER_MATERIALS, q.EMBEDDED: q.EMBEDDED_SHA}
    for name, digest in materials.items():
        require(sha(root / name) == digest, 'FFmpeg material mismatch: ' + name)
    supplements = q.json_members((root / q.SUPPLEMENT_INDEX).read_bytes())
    require(supplements['schemaVersion'] == 1, 'Unsupported license supplement index')
    covered = {q.SUPPLEMENT_INDEX}
    for entry in supplements['entries']:
        for row in entry['files']:
            name = q.SUPPLEMENTS + row['path']
            require(q.SUPPLEMENT_NAME.fullmatch(row['path']) and name in names
                    and sha(root / name) == row['sha256'].lower(), 'License supplement mismatch')
            covered.add(name)
    require(covered == {n for n in names if n.startswith(q.SUPPLEMENTS)},
            'Unindexed license supplement')
    channel = q.tomllib.loads((root / 'rust-toolchain.toml').read_text('utf-8-sig'))['toolchain']['channel']
    require(channel == '1.98.1', 'Review the pinned toolchain before running this rebuild')
    return {'cargo_lock_sha256': sha(lock), 'native_roots': roots, 'build_index_count': build_count,
            'locked_registry_count': len(locked), 'ffmpeg': materials,
            'license_supplements': len(covered)-1, 'toolchain': channel}

def build(root, target, package):
    phase('checking installed MSVC Rust tools')
    for parent in [root, *root.parents]:
        for filename in ('config.toml', 'config'):
            require(not os.path.lexists(parent / '.cargo' / filename),
                    'Choose a staging directory outside ancestor Cargo configuration')
    home, tmp, probe = work / 'h', work / 'tmp', work / 'probe'
    for directory in (home, target, tmp, probe):
        directory.mkdir()
    # Keep VS developer-shell discovery, excluding Cargo settings, custom
    # compilers and wrappers, proxy credentials, and inherited profile options.
    keep = {'PATH','PATHEXT','SYSTEMROOT','SYSTEMDRIVE','WINDIR','COMSPEC','USERNAME',
            'USERPROFILE','HOME','HOMEDRIVE','HOMEPATH','RUSTUP_HOME','PROGRAMFILES',
            'PROGRAMFILES(X86)','PROGRAMW6432','PROGRAMDATA','PROCESSOR_ARCHITECTURE',
            'NUMBER_OF_PROCESSORS','INCLUDE','LIB','LIBPATH','VSINSTALLDIR','VCINSTALLDIR',
            'VCTOOLSINSTALLDIR','WINDOWSSDKDIR','WINDOWSSDKVERSION','UNIVERSALCRTSDKDIR',
            'UCRTVERSION','VSCMD_ARG_TGT_ARCH','VSCMD_ARG_HOST_ARCH'}
    env = {k:v for k,v in os.environ.items() if k.upper() in keep}
    version = report['materials']['toolchain']
    env.update(CARGO_HOME=str(probe), CARGO_TARGET_DIR=str(target), CARGO_NET_OFFLINE='true',
               CARGO_TERM_COLOR='never', RUSTUP_AUTO_INSTALL='0', RUSTUP_TOOLCHAIN=version+'-'+runtime.TARGET,
               TEMP=str(tmp), TMP=str(tmp), TMPDIR=str(tmp), POWERSHELL_TELEMETRY_OPTOUT='1',
               POWERSHELL_UPDATECHECK='Off', GIT_TERMINAL_PROMPT='0', GIT_NO_LAZY_FETCH='1')
    for tool, arg in [('rustc.exe','-vV'),('cargo.exe','--version')]:
        exe = shutil.which(tool)
        require(exe, 'Install the pinned Rust MSVC toolchain and expose ' + tool + ' on PATH')
        result = subprocess.run([exe,arg], cwd=root, env=env, stdout=subprocess.PIPE,
                                stderr=subprocess.STDOUT, timeout=60)
        text = result.stdout.decode('utf-8', 'replace').strip()
        with log_file.open('a', encoding='utf-8') as log:
            print(text, file=log)
        require(not result.returncode, 'Cannot use installed ' + tool + ', see build.log')
        report[tool] = text
    require(('host: ' + runtime.TARGET) in report['rustc.exe'].splitlines() and
            ('release: ' + version) in report['rustc.exe'].splitlines(), 'Wrong Rust host or release')
    env['CARGO_HOME'] = str(home)
    require(not any(home.iterdir()) and not any(target.iterdir()), 'Nonempty Cargo cache or target')
    report['build'] = {'cargo_home': str(home), 'target_dir': str(target),
                       'empty_home_at_start': True, 'empty_target_at_start': True,
                       'offline': True, 'locked': True, 'native_preview': True,
                       'static_crt_requested': True, 'profile': 'release', 'target': runtime.TARGET}
    phase('building the archived release from verified crate archives')
    command = [pwsh, '-NoLogo', '-NoProfile', '-NonInteractive', '-File',
               str(root / 'scripts' / 'build-from-source.ps1'), '-NativePreview',
               '-OutputDirectory', str(package)]
    with log_file.open('ab') as log:
        code = subprocess.run(command, cwd=root, env=env, stdout=log, stderr=subprocess.STDOUT).returncode
    report['build']['exit_code'] = code
    require(code == 0, 'Offline source build failed, see build.log')
    require(sha(root / 'Cargo.lock') == report['materials']['cargo_lock_sha256'], 'Lockfile changed')
    require(not any((home / name).exists() for name in ('registry/cache','registry/src','git/checkouts')),
            'Unexpected external Cargo sources in the isolated home')

def local_assets(root, fonts):
    # A source-only delivery has no Git objects. Use the verified archive
    # bytes as the asset reference and explicitly report this weaker scope.
    assets = {}
    for name in (*pe.ASSETS, runtime.FONTS + 'DanmakuVoiceSerifSC-Black.woff2', q.EMBEDDED):
        blob = runtime.read_file(root / name, pe.MAX_ASSET)
        if name.endswith('.woff2'):
            require(blob.startswith(b'wOF2'), 'Invalid WOFF2: ' + name)
        if name.endswith('.rgba'):
            require(len(blob) == 32 * 32 * 4, 'Invalid tray texture')
        assets[name] = blob
    require(len({assets[runtime.FONTS + 'DanmakuVoiceSerifSC-' + weight + '.woff2']
                 for weight in ('Medium','Bold','Black')}) == 1, 'Different CJK font aliases')
    for stem in runtime.STEMS:
        name = stem + '.sfnt'
        woff = assets[runtime.FONTS + stem + '.woff2']
        blob = runtime.read_file(fonts / name, 64 * 1024 * 1024)
        require(len(woff) >= 48 and int.from_bytes(woff[8:12], 'big') == len(woff)
                and len(blob) == int.from_bytes(woff[16:20], 'big') and len(blob) >= 12
                and blob[:4] in (b'OTTO', b'\x00\x01\x00\x00') and blob[:6] == woff[4:8] + woff[12:14],
                'Invalid decoded font: ' + name)
        assets['OUT_DIR/' + name] = blob
    return assets

def audit(directory, root, fonts):
    meta = q.json_members(runtime.read_file(directory / 'preview.json', 65536))
    require(meta['sourceCommit'] == commit and meta['target'] == runtime.TARGET
            and meta['profile'] == 'release' and meta['qaFixtures'] is False
            and meta['crtModeRequested'] == 'Rust +crt-static' and meta['importAuditRequired'] is True
            and meta['officialSignInWindow']['file'] == runtime.AUTH and meta['portableRun'] == runtime.EXE
            and meta['offlineRun'] == runtime.EXE + ' --offline-engine'
            and not any(k.lower().startswith(('qa','nativelogintrial','nativereceivetrial'))
                        for k in meta if k != 'qaFixtures'), 'Unexpected preview metadata')
    if git:
        return runtime.check(SimpleNamespace(package_dir=directory, repo=repo, commit=commit,
                                             sfnt_dir=fonts, exe_sha256=None, dll_sha256=None))
    image, app = runtime.check_binary(directory, runtime.EXE, meta, None)
    _, dll = runtime.check_binary(directory, runtime.AUTH, meta['officialSignInWindow'], None)
    assets = pe.inspect(image, local_assets(root, fonts))
    require(assets['match'], 'Missing loaded source assets or SFNT data')
    return {'scope':'archive-reference-only','exe':app,'auth_dll':dll,'assets':assets['assets']}

def file_records(directory):
    files = {}
    for name in (runtime.EXE, runtime.AUTH, 'preview.json',
                 '启动弹幕语音.cmd', '使用独立配置.cmd', '打开账号引导.cmd'):
        data = runtime.read_file(directory / name, pe.MAX_PE)
        row = {'bytes': len(data), 'sha256': hashlib.sha256(data).hexdigest()}
        if name in (runtime.EXE, runtime.AUTH):
            row['contains_vendor_path_marker'] = b'DanmakuVoice-vendor-' in data
            row['contains_this_work_path'] = any(str(work).encode(enc) in data
                                                 for enc in ('utf-8','utf-16-le'))
        files[name] = row
    return files

def run():
    global q, pe, runtime
    sys.path.insert(0, str(tools))
    import qa_native_source_zip as q
    import qa_native_assets as pe
    import qa_native_runtime as runtime
    phase('verifying the source ZIP')
    report['source_zip_sha256'] = sha(source)
    require(pin == '-' or pin == report['source_zip_sha256'], 'Source ZIP SHA-256 mismatch')
    if git:
        verified = q.check(source, repo, commit)
        require(verified['zip_sha256'] == report['source_zip_sha256'], 'Source changed during Git check')
        report['git_verification'] = verified
    else:
        report['git_verification'] = 'No local Git tree. Commit is a claim of the source archive only.'
    prefix = 'DanmakuVoice-source-' + commit[:12] + '/'
    report['source_entries'] = extract(source, work / 's', prefix)
    require(sha(source) == report['source_zip_sha256'], 'Source ZIP changed during extraction')
    root, target, package = work / 's' / prefix, work / 't', work / 'preview'
    report['materials'] = source_materials(root)
    build(root, target, package)

    phase('checking x64 images, sign-in export, imports, decoder, fonts and tray')
    generated = target / runtime.TARGET / 'release' / 'build'
    dirs = [p for p in generated.glob('danmakuvoice-native-*/out') if any(p.glob('*.sfnt'))]
    require(len(dirs) == 1, 'Missing or ambiguous native-shell OUT_DIR')
    fonts = dirs[0]
    sfnt = {p.name: sha(p) for p in fonts.glob('*.sfnt')}
    require(set(sfnt) == {stem+'.sfnt' for stem in runtime.STEMS} and len(set(sfnt.values())) == 3,
            'Expected the three distinct DirectWrite-generated SFNT files')
    report['sfnt_directory'] = str(fonts)
    report['sfnt_sha256'] = sfnt
    report['package_directory'] = str(package)
    report['rebuilt_files'] = file_records(package)
    report['runtime_audit'] = audit(package, root, fonts)
    report['offline_build_verified'] = True

    if compare != '-':
        phase('comparing the delivered package')
        candidate = Path(compare)
        comparison = report['comparison'] = {}
        if candidate.is_file():
            comparison['zip_sha256'] = sha(candidate)
            extract(candidate, work / 'compare')
            manifests = list((work / 'compare').rglob('preview.json'))
            require(len(manifests) == 1, 'Expected one ordinary preview manifest in package ZIP')
            candidate = manifests[0].parent
        files = comparison['delivered_files'] = file_records(candidate)
        different = [name for name, row in files.items()
                     if row['sha256'] != report['rebuilt_files'][name]['sha256']]
        comparison['different_files'] = different
        comparison['all_key_files_identical'] = not different
        if different:
            comparison['note'] = ('Hash differences are real. Build paths, linker timestamps and tool '
                                  'versions may contribute. Path markers do not establish causality.')
            print('Different SHA-256: ' + ', '.join(different), flush=True)
        comparison['runtime_audit'] = audit(candidate, root, fonts)
    report['result'] = 'offline-rebuild-verified'
    report['stage'] = 'complete'

try:
    run()
except Exception as error:
    report['error'] = str(error)
    with log_file.open('a', encoding='utf-8') as log:
        traceback.print_exc(file=log)
    print('Failed at ' + report['stage'] + ': ' + str(error), file=sys.stderr)
finally:
    report['elapsed_seconds'] = round(time.monotonic() - started, 3)
    with report_file.open('x', encoding='utf-8') as output:
        json.dump(report, output, ensure_ascii=False, indent=2)
        output.write('\n')
    print(report_file)
sys.exit(0 if report['result'] == 'offline-rebuild-verified' else 1)
'@
& $python -I -B -X utf8 -c $driver $tools $source $Commit.ToLowerInvariant() $destination $pin $compare $pwsh
if ($LASTEXITCODE) { throw "Offline rebuild failed ($LASTEXITCODE). Inspect offline-rebuild.json and build.log in $destination." }
