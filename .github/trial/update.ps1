$ErrorActionPreference = 'Continue'
$base = 'https://github.com/mathbook3948/dotori/releases/download'
$work = "$env:RUNNER_TEMP\trial"; New-Item -ItemType Directory -Force $work | Out-Null
Invoke-WebRequest "$base/v0.1.4/dotori-v0.1.4-windows-x64-setup.exe" -OutFile "$work\old.exe"
Start-Process "$work\old.exe" -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-' -Wait
$app = "$env:LOCALAPPDATA\Programs\dotori\dotori.exe"
function Version { Start-Process $app -ArgumentList '--version' -Wait -RedirectStandardOutput "$work\v.txt" -NoNewWindow; Get-Content "$work\v.txt" }
function Show { Get-CimInstance Win32_Process -Filter "Name='dotori.exe'" | Format-Table ProcessId,ParentProcessId,CommandLine -AutoSize -Wrap | Out-String -Width 300 }
"installed: $(Version)"
Start-Process $app
Start-Sleep 15
Get-Process dotori | Stop-Process -Force
Start-Sleep 2
python .github/trial/done.py
Start-Process $app
Start-Sleep 15
Start-Process $app -ArgumentList 'window'
Start-Process $app -ArgumentList 'settings'
Start-Process python -ArgumentList '.github/trial/linger.py',"`"$app`"" -WindowStyle Hidden
Start-Sleep 10
"running:"; Show
$updates = "$env:APPDATA\dotori\cache\updates"
New-Item -ItemType Directory -Force "$updates\helper" | Out-Null
Invoke-WebRequest "$base/v0.1.5/dotori-v0.1.5-windows-x64-setup.exe" -OutFile "$updates\dotori-v0.1.5-windows-x64-setup.exe"
Copy-Item $app "$updates\helper\dotori.exe"
Start-Process "$updates\helper\dotori.exe" -ArgumentList 'update',"`"$app`"",'setup',"`"$updates\dotori-v0.1.5-windows-x64-setup.exe`"" -RedirectStandardError "$updates\update.log"
python .github/trial/quit.py "$app" close
Start-Sleep 10
"after closing at once:"; Show
python .github/trial/quit.py "$app" drain
$t0 = Get-Date
foreach ($i in 1..10) { Start-Sleep 2; "after $(((Get-Date) - $t0).TotalSeconds)s:"; Show }
"update.log:"; Get-Content "$updates\update.log"
"now: $(Version)"
Get-ChildItem "$env:LOCALAPPDATA\Programs\dotori" | Format-Table Name,Length,LastWriteTime
Get-ChildItem "$env:TEMP" -Filter 'Setup Log*' | ForEach-Object { "== $_"; Get-Content $_.FullName -Tail 60 }
