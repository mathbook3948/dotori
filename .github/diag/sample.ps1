# Samples sockets, processes and memory every second until the stop file appears.
param([string]$Out, [string]$Stop)
while (-not (Test-Path $Stop)) {
  $tcp = Get-NetTCPConnection -ErrorAction SilentlyContinue
  $udp = (Get-NetUDPEndpoint -ErrorAction SilentlyContinue | Measure-Object).Count
  $states = ($tcp | Group-Object State | ForEach-Object { "$($_.Name)=$($_.Count)" }) -join ' '
  $os = Get-CimInstance Win32_OperatingSystem
  $np = (Get-Counter '\Memory\Pool Nonpaged Bytes' -ErrorAction SilentlyContinue).CounterSamples[0].CookedValue
  $procs = (Get-Process | Measure-Object).Count
  Add-Content $Out ("{0} tcp={1} {2} udp={3} procs={4} freeMB={5} nonpagedMB={6:N0}" -f (Get-Date -Format HH:mm:ss), ($tcp | Measure-Object).Count, $states, $udp, $procs, [int]($os.FreePhysicalMemory/1024), ($np/1MB))
  Start-Sleep -Milliseconds 500
}
