# Locale-independent equivalent of the Process private working-set gauge.
# Callers supply only pre-verified PIDs and must check creation identity again
# after this query. The performance class identifies instances only by PID.
function Get-AuditPrivateWorkingSet([int[]]$ProcessIds) {
    $bytesById = @{}
    $ids = @($ProcessIds | Where-Object { $_ -gt 0 } | Sort-Object -Unique)
    # Keep WQL expression complexity bounded for unusually large trees.
    $batchSize = 32
    for ($offset = 0; $offset -lt $ids.Count; $offset += $batchSize) {
        $last = [Math]::Min($ids.Count - 1, $offset + $batchSize - 1)
        $requested = @{}
        $terms = foreach ($processId in $ids[$offset..$last]) {
            $requested[[int]$processId] = $true
            "IDProcess = $processId"
        }
        try {
            $items = @(Get-CimInstance -ClassName Win32_PerfRawData_PerfProc_Process -Property IDProcess,WorkingSetPrivate -Filter ($terms -join ' OR ') -ErrorAction Stop)
        } catch {
            Write-Verbose 'CIM private working set unavailable for a selected PID batch.'
            continue
        }
        foreach ($item in $items) {
            $processId = $item.IDProcess -as [int]
            if ($null -eq $processId -or !$requested.ContainsKey($processId)) { continue }
            if ($bytesById.ContainsKey($processId)) {
                # The provider returned ambiguous instances. Never pick one.
                $bytesById[$processId] = $null
                continue
            }
            $value = $item.WorkingSetPrivate
            $bytesById[$processId] = if (($value -is [int] -or $value -is [long] -or
                $value -is [uint32] -or $value -is [uint64]) -and $value -ge 0 -and
                $value -le [long]::MaxValue) {
                [long]$value
            } else {
                $null
            }
        }
    }
    return $bytesById
}
