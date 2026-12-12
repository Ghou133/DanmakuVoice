#requires -Version 7
# Static native MSVC builds only. Map Rust source paths to stable labels.
# Use the PDB basename and a deterministic PE timestamp for both native targets.
function Get-NativeReleaseFlags {
    [CmdletBinding()]
    param(
        [Parameter(Mandatory)][string]$Root,
        [Parameter(Mandatory)][string]$TargetDirectory,
        [string]$VendorDirectory
    )
    $workspace=[IO.Path]::GetFullPath($Root)
    $target=[IO.Path]::GetFullPath($TargetDirectory)
    if($VendorDirectory){
        $sources=@([IO.Path]::GetFullPath($VendorDirectory))
    } else {
        # Ask only for paths of locked crate sources. Avoid assuming a specific
        # Cargo home or registry folder name. Never fetch missing dependencies.
        $raw = & cargo metadata --offline --locked --format-version 1 --filter-platform x86_64-pc-windows-msvc --manifest-path (Join-Path $workspace 'Cargo.toml')
        if($LASTEXITCODE){throw 'Cannot identify local sources for the native Release.'}
        $meta=($raw -join [Environment]::NewLine) | ConvertFrom-Json -AsHashtable -Depth 100
        $sources=@($meta.packages | Where-Object { $_.source -like 'registry+*' } |
            ForEach-Object { [IO.Path]::GetDirectoryName([IO.Path]::GetDirectoryName($_.manifest_path)) } |
            Sort-Object -Unique)
        if(!$sources.Count){throw 'Missing locked registry source directories.'}
    }
    $flags=@('-C','target-feature=+crt-static','-C','link-arg=/Brepro','-C','link-arg=/PDBALTPATH:%_PDB%')
    # rustc uses the last match. Put target and dependencies after the checkout
    # so that e.g. an in-tree target and an external one map to the same name.
    $prefixes=@(
        @{from=$workspace;to='DanmakuVoice'}
        @{from=$target;to='DanmakuVoice-objects'}
        foreach($path in $sources){@{from=$path;to='DanmakuVoice-crates'}}
    )
    foreach($pair in $prefixes){
        $full=[IO.Path]::TrimEndingDirectorySeparator($pair.from)
        if($full.Contains([char]31)){throw 'Invalid build path for Cargo.'}
        foreach($dir in @($full,$full.Replace('\','/')) | Select-Object -Unique) {
            $flags+="--remap-path-prefix=$dir=$($pair.to)"
        }
    }
    return $flags -join [char]31
}
