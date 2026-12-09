$ErrorActionPreference = 'Stop'
$legacy = (git show ff2747b:crates/desktop/ui/app.js) -join "`n"
$native = (git show ce16fc8:crates/native-shell/src/voices.rs) -join "`n"
if (!$legacy.Contains("else await command('audition.catalog'") -or !$legacy.Contains("if (added) await command('audition'")) { throw 'Legacy dispatch not identified.' }
$rows = [regex]::Match($native, '(?s)for \(voice, label\) in &self\.catalog.*?\}\s*\}\);')
if (!$rows.Success -or !$rows.Value.Contains('add_enabled(!added') -or !$rows.Value.Contains('VoiceAction::AddCatalog') -or $rows.Value.Contains('Audition')) { throw 'The pre-fix catalog at ce16fc8 does not match the expected reproduction.' }
Write-Output 'REPRODUCED (source only): ce16fc8 native catalog offers add only and disables saved rows.'
