$ErrorActionPreference = 'Stop'
$legacy = (git show ff2747b:crates/desktop/ui/app.js) -join "`n"
$native = (git show HEAD:crates/native-shell/src/voices.rs) -join "`n"
if (!$legacy.Contains("else await command('audition.catalog'") -or !$legacy.Contains("if (added) await command('audition'")) { throw 'Legacy dispatch not identified.' }
$rows = [regex]::Match($native, '(?s)for \(voice, label\) in &self\.catalog.*?\}\s*\}\);')
if (!$rows.Success -or !$rows.Value.Contains('add_enabled(!added') -or !$rows.Value.Contains('VoiceAction::AddCatalog') -or $rows.Value.Contains('Audition')) { throw 'Native catalog changed; inspect again.' }
Write-Output 'REPRODUCED (source only): native catalog offers add only and disables saved rows.'
