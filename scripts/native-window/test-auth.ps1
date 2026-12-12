#requires -Version 7.0
# Account flow, fresh directory, intentionally blocked network. Never signs in.
param([Parameter(Mandatory)][string]$Exe,[Parameter(Mandatory)][string]$OutputDirectory,
      [ValidateSet('Account','Direct')][string]$Mode='Account')
$ErrorActionPreference='Stop'
& "$PSScriptRoot\window.ps1" -Exe $Exe -OutputDirectory $OutputDirectory -Mode $Mode -Visible -Test {
    if($Mode -eq 'Direct' -and ($si.ArgumentList.Count -or $profileRoot -cne (Join-Path $root 'app'))){
        throw 'The no-argument portable copy must keep a separate profile next to its executable'
    }
    Set-LakeFront
    Invoke-LakeClick '进入湖面，下次直接打开'
    Invoke-LakeClick '设置'
    Invoke-LakeClick '声音'
    Save-LakePage voices 200
    if(!(@(Get-LakeNodes | Where-Object {$_.Current.Name -ceq '官方网页登录'}).Count)){
        Invoke-LakeClick '选择声音服务'
        Save-LakePage add 200
        if(!(@(Get-LakeNodes | Where-Object {$_.Current.Name -ceq '官方网页登录'}).Count)){
            Invoke-LakeClick '豆包'
        }
    }
    $before=Get-LakeAuth
    if($before.modules.Count -ne 0 -or $before.authWindow){throw 'Unexpected eager web host'}
    $results=@()
    foreach($attempt in 1,2) {
        Invoke-LakeClick '官方网页登录' -Delay 100
        $until=$watch.ElapsedMilliseconds+10000
        do {Start-Sleep -Milliseconds 65; $auth=Get-LakeAuth} until ($auth.authWindow -or $watch.ElapsedMilliseconds -gt $until)
        if(!$auth.authWindow -or 'danmakuvoice_doubao_auth_window.dll' -notin $auth.modules){throw 'Missing auth window or DLL'}
        Start-Sleep -Milliseconds 850
        $win=Get-LakeState $auth.authWindow
        if(!$win.visible){throw 'Authorization HWND was not shown'}
        Write-LakeTrace 'authorization' $win
        $sent=$watch.ElapsedMilliseconds
        Send-LakeMessage 16 0 0 $auth.authWindow
        do { Start-Sleep -Milliseconds 25; $after=Get-LakeAuth }until(!$after.authWindow -or $watch.ElapsedMilliseconds -gt ($sent+2000))
        $elapsed=$watch.ElapsedMilliseconds-$sent
        Write-LakeTrace 'authorization-close-ms' $elapsed
        if($after.authWindow){throw 'Auth dialog still present after two seconds'}
        Start-Sleep -Milliseconds 400
        $results += [ordered]@{attempt=$attempt;opened=$auth;state=$win;closed=$after;ms=$elapsed;main=(Get-LakeState)}
        [ordered]@{before=$before;trials=$results}|ConvertTo-Json -Depth 6|Set-Content "$run\auth.json"
    }
    Invoke-LakeClick '关闭设置'; Save-LakePage lake-back
}
