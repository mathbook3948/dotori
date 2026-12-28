$ErrorActionPreference = 'Continue'
$json = cargo nextest list -p dotori --test e2e --locked --message-format json 2>$null | Where-Object { $_.StartsWith('{') } | ConvertFrom-Json
$bin = $json.'rust-suites'.'dotori::e2e'.'binary-path'
"binary $bin"
$cdb = 'C:\Program Files (x86)\Windows Kits\10\Debuggers\x64\cdb.exe'
"cdb $(Test-Path $cdb)"
Set-Location crates/app
New-Item -ItemType Directory -Force C:\hunt | Out-Null
$until = (Get-Date).AddMinutes(40)
$running = @(); $n = 0; $hung = @{}; $done = 0; $bad = 0
$names = 'an_ask_to_quit_ends_dotori_and_closes_its_windows'
while ((Get-Date) -lt $until -and $hung.Count -lt 3) {
  while ($running.Count -lt 16) {
    $n++
    $p = Start-Process $bin -ArgumentList '--exact', $names, '--nocapture' -PassThru -NoNewWindow -RedirectStandardOutput "C:\hunt\$n.out" -RedirectStandardError "C:\hunt\$n.err"
    $null = $p.Handle
    $running += [pscustomobject]@{ N = $n; P = $p; At = Get-Date }
  }
  Start-Sleep -Milliseconds 200
  $next = @()
  foreach ($r in $running) {
    if ($r.P.HasExited) {
      $done++
      if ($r.P.ExitCode -ne 0) { $bad++; "== run $($r.N) failed after $(((Get-Date) - $r.At).TotalSeconds)"; Get-Content "C:\hunt\$($r.N).out", "C:\hunt\$($r.N).err" }
      continue
    }
    $next += $r
    if (((Get-Date) - $r.At).TotalSeconds -gt 60 -and -not $hung.ContainsKey($r.N)) {
      $hung[$r.N] = 1
      "== run $($r.N) hangs, $done runs done"
      $kids = Get-CimInstance Win32_Process -Filter "ParentProcessId=$($r.P.Id)"
      foreach ($k in $kids) {
        "-- $($k.ProcessId) $($k.CommandLine)"
        Get-CimInstance Win32_Process -Filter "ParentProcessId=$($k.ProcessId)" | ForEach-Object { "   child $($_.ProcessId) $($_.CommandLine)" }
        & $cdb -pv -p $k.ProcessId -y (Split-Path $k.ExecutablePath) -c '~*kc 60; q'
      }
      $home1 = Join-Path $env:TEMP "dotori-e2e-asked-to-quit-$($r.P.Id)"
      Get-Content (Join-Path $home1 'daemon.log')
    }
  }
  $running = $next
}
"done $done bad $bad hung $($hung.Count)"
$running | ForEach-Object { Stop-Process -Id $_.P.Id -Force -ErrorAction SilentlyContinue }
exit 1
