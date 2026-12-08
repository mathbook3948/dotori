# Samples TCP connections every second until the stop file appears.
param([string]$Out, [string]$Stop)
$peak = 0
while (-not (Test-Path $Stop)) {
  $all = Get-NetTCPConnection -ErrorAction SilentlyContinue
  $n = ($all | Measure-Object).Count
  $states = ($all | Group-Object State | ForEach-Object { "$($_.Name)=$($_.Count)" }) -join ' '
  Add-Content $Out "$(Get-Date -Format HH:mm:ss) total=$n $states"
  if ($n -gt $peak) {
    $peak = $n
    $by = $all | Group-Object { "$($_.State) local=$($_.LocalPort) remote=$($_.RemotePort)" } | Sort-Object Count -Descending | Select-Object -First 15
    $ports = $all | ForEach-Object { if ($_.LocalPort -lt $_.RemotePort -or $_.RemotePort -eq 0) { $_.LocalPort } else { $_.RemotePort } } | Group-Object | Sort-Object Count -Descending | Select-Object -First 10
    $procs = $all | Group-Object OwningProcess | Sort-Object Count -Descending | Select-Object -First 10 | ForEach-Object { $p = Get-Process -Id $_.Name -ErrorAction SilentlyContinue; "$($_.Count) pid=$($_.Name) $($p.ProcessName) $($p.Path)" }
    Set-Content "$Out.peak" (@("peak=$n at $(Get-Date -Format HH:mm:ss)", "-- by state/ports", ($by | ForEach-Object { "$($_.Count) $($_.Name)" }), "-- by service port", ($ports | ForEach-Object { "$($_.Count) $($_.Name)" }), "-- by process", $procs) | ForEach-Object { $_ })
  }
  Start-Sleep -Seconds 1
}
