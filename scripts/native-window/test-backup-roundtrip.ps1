#requires -Version 7.0
# Windows QA build only. Simulate the JSON picker result, then exercise the
# real export, review, cancel, restore and reopen through the application UI.
param(
    [Parameter(Mandatory)][string]$Exe,
    [Parameter(Mandatory)][string]$OutputDirectory
)
$ErrorActionPreference = 'Stop'
$backupTest = @{
    root = [IO.Path]::GetFullPath($OutputDirectory)
    optIn = 'DV_QA_BACKUP_RESIDENT_ROOT_V1'
    home = $null
    hash = $null
}
if (Test-Path -LiteralPath $backupTest.root) { throw 'Use a new test directory' }
$window = Join-Path $PSScriptRoot 'window.ps1'
$residentDriver = Join-Path $PSScriptRoot 'resident.ps1'
$launch = @{Exe=$Exe; OutputDirectory=$backupTest.root; Mode='Bench'; Visible=$true; Width=1040; Height=740}

function Assert-BackupLaunch {
    if ($Mode -cne 'Bench' -or $root -cne $backupTest.root -or
        $si.FileName -cne $bin -or $si.ArgumentList.Count -ne 2 -or
        $si.ArgumentList[0] -cne '--qa-resident' -or $si.ArgumentList[1] -cne $profileRoot -or
        $profileRoot -cne (Join-Path $run 'resident') -or (Test-Path -LiteralPath $profileRoot)) {
        throw 'Expected a fresh resident test launch'
    }
}
function Assert-BackupHome {
    $homePath = $backupTest.home
    if (!$homePath -or ![IO.Path]::IsPathFullyQualified($homePath) -or
        [IO.Path]::GetFullPath($homePath) -cne $homePath -or
        [IO.Path]::GetRelativePath($backupTest.root, $homePath) -cnotmatch '^run-\d{8}-\d{6}-\d{3}\\resident$') {
        throw 'Unexpected test profile path'
    }
    foreach ($dir in $backupTest.root, (Split-Path -Parent $homePath), $homePath,
        (Join-Path $homePath 'DanmakuVoice-native-internal')) {
        $info = Get-Item -LiteralPath $dir -Force
        if (!$info.PSIsContainer -or ($info.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw 'Unexpected test directory or redirect'
        }
    }
}
function Assert-BackupProcess {
    Assert-LakeHandle
    Assert-BackupHome
    if ($p.HasExited -or $p.StartInfo.FileName -cne $bin -or
        $si.ArgumentList.Count -ne 2 -or $si.ArgumentList[1] -cne $backupTest.home -or
        $a.Current.ProcessId -ne $p.Id) { throw 'Wrong process or profile' }
}
function Assert-BackupPicker {
    Assert-BackupProcess
    if ($si.ArgumentList[0] -cne '--qa-resident' -or
        $si.Environment[$backupTest.optIn] -cne $backupTest.home -or
        $profileRoot -cne $backupTest.home -or
        $database -cne (Join-Path $profileRoot 'DanmakuVoice-native-internal\danmakuvoice.sqlite3')) {
        throw 'The picker simulation is not armed for this resident test process'
    }
    $status = Send-ResidentCommand
    if ($status.live.running -or $status.dials -or $status.playing -or $status.pending) {
        throw 'Expected an idle, disconnected memory profile'
    }
}

# Only inspect the generated JSON and the rules, live settings and public IDs in
# the new SQLite files. No account, protected value or credential is read.
$backupCheck = @'
import hashlib, json, pathlib, re, sqlite3, stat, sys
from contextlib import closing

home = pathlib.Path(sys.argv[1])
mode = sys.argv[2]
assert mode in ('exported', 'changed', 'restored')
def checked(path, directory=False):
    assert path.resolve(strict=True) == path
    meta = path.stat()
    assert not meta.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT
    if directory:
        assert path.is_dir()
    else:
        assert path.is_file() and meta.st_nlink == 1
    return path

checked(home, True)
folder = checked(home / 'DanmakuVoice-native-internal', True)
source = checked(home / 'qa-backup-roundtrip.json')
assert 0 < source.stat().st_size <= 16 * 1024 * 1024
raw = source.read_bytes()
digest = hashlib.sha256(raw).hexdigest()
if mode != 'exported':
    assert digest == sys.argv[3], 'Backup changed'
backup = json.loads(raw)
assert backup['format_version'] == 4
assert set(backup) <= {'format_version','connections','presets','bindings','rules',
                      'live_settings','dots_settings','fish_audio_settings'}
assert len(backup['connections']) == len(backup['presets']) == 1
assert backup['connections'][0]['id'] == backup['presets'][0]['id'] == 'memory'
assert backup['connections'][0]['has_credential'] is False
assert backup['presets'][0]['connection_id'] == 'memory'
assert backup['bindings'] == []
assert backup['live_settings']['room_id'] == 77
assert backup['rules']['default_preset_id'] == 'memory'
assert backup['rules']['events']['free_gift_on'] is True
def check_keys(value):
    if isinstance(value, dict):
        for key, item in value.items():
            if key != 'has_credential':
                assert not re.search(r'sessdata|bili_jct|secret|cookie|token|credential|api_key|password', key, re.I)
            check_keys(item)
    elif isinstance(value, list):
        for item in value:
            check_keys(item)
check_keys(backup)

def check_database(path, free_gift):
    uri = checked(path).as_uri() + '?mode=ro'
    with closing(sqlite3.connect(uri, uri=True)) as db:
        db.execute('PRAGMA query_only = ON')
        values = dict(db.execute("SELECT key, json FROM settings WHERE key IN ('rules','live')"))
        rules = json.loads(values['rules'])
        assert rules['events']['free_gift_on'] is free_gift
        rules['events']['free_gift_on'] = True
        assert rules == backup['rules']
        assert json.loads(values['live']) == backup['live_settings']
        assert db.execute('SELECT id FROM connections').fetchall() == [('memory',)]
        assert db.execute('SELECT id, connection_id FROM presets').fetchall() == [('memory','memory')]
        assert db.execute('SELECT COUNT(*) FROM bindings').fetchone() == (0,)

check_database(folder / 'danmakuvoice.sqlite3', mode != 'changed')
rollbacks = list(checked(folder / 'backups', True).glob('before-legacy-import-*.sqlite3'))
assert len(rollbacks) == int(mode == 'restored'), 'Unexpected rollback count'
if rollbacks:
    assert re.fullmatch(r'before-legacy-import-\d+-[a-f0-9-]{36}\.sqlite3', rollbacks[0].name)
    check_database(rollbacks[0], False)
print(digest)
'@

function Assert-BackupSnapshot([ValidateSet('exported','changed','restored')][string]$Stage) {
    Assert-BackupProcess
    $digest = python -I -B -c $backupCheck $backupTest.home $Stage "$($backupTest.hash)"
    if ($LASTEXITCODE -or $digest -cnotmatch '^[a-f0-9]{64}$') { throw "Snapshot mismatch at $Stage" }
    if (!$backupTest.hash) { $backupTest.hash = $digest }
    if ($backupTest.hash -cne $digest) { throw 'Original backup changed' }
    Write-LakeTrace 'backup-verified' @{stage=$Stage;sha256=$digest;sqlite='read-only'}
}
function Open-BackupRules {
    Invoke-LakeClick '播报规则'
    if (!(Get-LakeEntries | Where-Object name -ceq '免费礼物也读')) {
        Invoke-LakeClick '播报哪些消息'
    }
}
function Assert-FreeGift([string]$Expected) {
    $control = @(Get-LakeEntries | Where-Object { $_.kind -ceq 'CheckBox' -and $_.name -ceq '免费礼物也读' })
    if ($control.Count -ne 1 -or $control[0].checked -cne $Expected) {
        throw "Unexpected restored gift setting, expected $Expected"
    }
}
function Open-BackupReview {
    Assert-BackupPicker
    Invoke-LakeClick '从备份恢复'
    [void](Find-LakeNode '确认恢复' Button -Timeout 5000)
    [void](Find-LakeNode '取消恢复' Button)
    [void](Find-LakeNode '备份 v4 · 连接 1 · 声音 1 · 绑定 0')
    [void](Find-LakeNode '确认后先创建回滚备份，不导入登录信息或密钥。取消不会更改当前配置。')
    Assert-BackupSnapshot changed
}

& $window @launch -Prepare {
    Assert-BackupLaunch
    # Fail before clicking any picker if an ordinary or older EXE was supplied.
    python -I -B -c "import mmap,sys
with open(sys.argv[1],'rb') as f, mmap.mmap(f.fileno(), 0, access=mmap.ACCESS_READ) as image:
    assert any(image.find(sys.argv[2].encode(enc)) >= 0 for enc in ('ascii','utf-16-le'))" $bin $backupTest.optIn
    if ($LASTEXITCODE) { throw 'Rebuild the QA executable with --features qa-resident' }
    $backupTest.home = $profileRoot
    $si.Environment[$backupTest.optIn] = $profileRoot
} -Test {
    . $residentDriver
    Set-LakeFront
    Assert-BackupPicker
    Write-LakeTrace 'picker' 'Simulated fixed JSON path for this QA process only'
    $file = Join-Path $backupTest.home 'qa-backup-roundtrip.json'
    if (Test-Path -LiteralPath $file) { throw 'Expected a new export destination' }
    Invoke-LakeClick '设置'
    Open-BackupRules
    Assert-FreeGift Off
    Invoke-LakeClick '免费礼物也读' CheckBox -Delay 1100
    Assert-FreeGift On
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '通用' -Delay 750
    Assert-BackupPicker
    Invoke-LakeClick '导出备份'
    [void](Find-LakeNode '重新导出' Button -Timeout 5000)
    Assert-BackupSnapshot exported
    $bytes = (Get-Item -LiteralPath $file).Length
    [void](Find-LakeNode "备份已保存 · $bytes 字节")
    Save-LakePage exported

    Assert-BackupPicker
    Invoke-LakeClick '重新导出'
    [void](Find-LakeNode '重试导出' Button -Timeout 5000)
    Assert-BackupSnapshot exported
    Save-LakePage overwrite-refused

    Invoke-LakeClick '返回设置'
    Open-BackupRules
    Assert-FreeGift On
    Invoke-LakeClick '免费礼物也读' CheckBox -Delay 1100
    Assert-FreeGift Off
    Assert-BackupSnapshot changed
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '通用' -Delay 750
    Open-BackupReview
    Save-LakePage review
    Invoke-LakeClick '取消恢复'
    [void](Find-LakeNode '从备份恢复' Button)
    Assert-BackupSnapshot changed
    Invoke-LakeClick '返回设置'
    Open-BackupRules
    Assert-FreeGift Off
    Save-LakePage cancelled
    Invoke-LakeClick '返回设置'
    Invoke-LakeClick '通用' -Delay 750
    Open-BackupReview
    Assert-BackupPicker
    Invoke-LakeClick '确认恢复' -Delay 900
    [void](Find-LakeNode '配置已恢复。' -Timeout 5000)
    Assert-BackupSnapshot restored
    Save-LakePage restored
    Invoke-LakeClick '返回设置'
    Open-BackupRules
    Assert-FreeGift On
    Save-LakePage restored-rules
}

# The resident launcher always seeds a new directory. Reopen the exact first
# database in offline mode through the same verified private copy instead.
& $window @launch -Reopen -Prepare {
    Assert-BackupLaunch
    Assert-BackupHome
    $si.ArgumentList.Clear()
    $si.ArgumentList.Add('--local-profile')
    $si.ArgumentList.Add($backupTest.home)
    $si.RedirectStandardInput = $false
    [void]$si.Environment.Remove($backupTest.optIn)
} -Test {
    Set-LakeFront
    Assert-BackupProcess
    if ($si.ArgumentList[0] -cne '--local-profile' -or $si.Environment.ContainsKey($backupTest.optIn)) {
        throw 'Expected a readback with the picker simulation disabled'
    }
    Assert-BackupSnapshot restored
    Invoke-LakeClick '设置'
    Open-BackupRules
    Assert-FreeGift On
    Save-LakePage reopened
}
