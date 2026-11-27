# Minimal launcher for the RYUKI-7900XT comparison run, called by NeptuneFork\tools\measure.ps1
# with the same parameters as NeptuneRun\play-zm.ps1. Unlike that one it injects NO settings of
# its own: like RYUKI's scripts\play.ps1 it clears every VICTORY_* variable except the paths and
# the measurement ones, then sets exactly what -Env gives (measure.ps1's 12 GB defaults + RYUKI's
# play.ps1 settings). Series X: no --console argument (as play.ps1 and play-zm -SeriesX).
param(
  [Parameter(Mandatory = $true)][string]$Game,
  [switch]$SeriesX,
  [switch]$Stats, [string]$Tag = '',
  [string]$Env = ''
)
if (-not (Test-Path -LiteralPath $Game)) { "Not found: $Game"; exit 1 }
$keep = 'VICTORY_CONFIG', 'VICTORY_GAME_DIR', 'VICTORY_CACHE_DIR', 'VICTORY_DATA_DIR', 'VICTORY_LOG', 'VICTORY_FRAMETIME_DUMP'
Get-ChildItem Env:VICTORY_* | Where-Object { $_.Name -notin $keep } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
$set = [ordered]@{}
foreach ($pair in ($Env -split ';')) { if ($pair -match '^\s*([A-Z0-9_]+)\s*=\s*(.*)$') { $set[$Matches[1]] = $Matches[2] } }
foreach ($k in $set.Keys) { Set-Item -Path ("Env:" + $k) -Value $set[$k] }
# A measured run takes only what -Env gives: not the in-game settings panel's file (victory-settings.txt).
$env:VICTORY_SETTINGS = '0'
$env:VICTORY_GAME_DIR = Split-Path -Parent (Resolve-Path -LiteralPath $Game)
if (Get-Process victory -ErrorAction SilentlyContinue) { 'The game is already running.'; exit 1 }
Set-Location $PSScriptRoot
$exe = Join-Path $PSScriptRoot 'victory.exe'
if (-not $Tag) { $Tag = Get-Date -Format 'MMdd-HHmm' }
$log = Join-Path $PSScriptRoot "stats$Tag.log"
Get-ChildItem Env:VICTORY_* | Sort-Object Name | ForEach-Object { "$($_.Name)=$($_.Value)" } | Set-Content (Join-Path $PSScriptRoot "env$Tag.txt")
if (-not $env:VICTORY_LOG) { $env:VICTORY_LOG = 'victory_gpu=info,warn' }
$argv = @('run', "`"$Game`"", '--execute')
# VICTORY_ZM_CONSOLE=series-s|series-x in -Env picks the console model (`--console`); it is the
# launcher's own and is not left in the game's environment. Unset: the game's default (Series X).
if ($env:VICTORY_ZM_CONSOLE) { $argv += @('--console', $env:VICTORY_ZM_CONSOLE.Trim()); Remove-Item Env:VICTORY_ZM_CONSOLE }
Start-Process -FilePath $exe -ArgumentList $argv -NoNewWindow -Wait -RedirectStandardError $log -RedirectStandardOutput "$log.out"
