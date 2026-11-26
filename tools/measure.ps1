# One measured game run with the repository's own tools, for A/B comparisons.
#
#   .\measure.ps1 -Tag base -SeriesX
#   .\measure.ps1 -Tag c89fc475 -SeriesX -Env 'VICTORY_SOMETHING=1'
#
# Uses play-zm.ps1 -Stats (the log), VICTORY_FRAMETIME_DUMP (frame time split into prepare, GPU,
# copies, textures, copy-back, card waits, plus the worst and average frame of each interval)
# and memwatch.ps1 (RAM, commit, paging, VRAM every 2 s). It stops the game after -Minutes and
# writes summary.txt next to the raw files. Everything goes to <RunDir>\runs\<Tag>, outside the
# repository (docs/asset-policy.md): the game's logs are derived data.
#
# Latency: input_to_display_ms (input read since the previous present to the vblank the frame was shown at) and
# input_to_display_pipelined_ms (the read one present earlier) bound input-to-photon; see frametime.rs.
#
# Cache: one shared persistent cache, -CacheDir (D:\NeptuneCache by default; passed to the game
# as VICTORY_CACHE_DIR). It is outside %LOCALAPPDATA% on purpose: a process packaged by Windows
# (an app sandbox, such as an agent's) has %LOCALAPPDATA% writes redirected into its own package
# folder, where other launches never see them. Every run adds to it: translated shaders
# (shaders\, one file per translation) and the pipeline library and early list (pipelines\,
# saved by each run with what it compiled and drew with). After a translator change, warm into
# it: $env:VICTORY_CACHE_DIR='D:\NeptuneCache'; $env:VICTORY_GAME_DIR='<dump>'; victory.exe warm
#
# Comparable runs need the same pipeline state at start: each run saves the pipelines it started
# from in <run>\pipelines-start (with hashes in run.txt). For an A/B pair, give the second run
# -PipelinesFrom <first run>\pipelines-start: that state is put back first. The shared cache
# keeps whatever the last run saved, so nothing compiled is lost. Compare runs only when
# summary.txt's "cache state at start" lines match.
#
# Rules for comparable runs: same -Game, same console mode, same -Minutes, nothing else heavy
# running (no cargo build by either agent), the game window left alone (auto-A taps through the
# start screens). Different driver = new baseline.
param(
  [Parameter(Mandatory = $true)][string]$Tag,
  [string]$Game = 'C:\Users\eloit\Downloads\mondump\game_scarlett_master.exe',
  [string]$RunDir = 'C:\Users\eloit\Documents\NeptuneRun-ryuki',   # holds victory.exe and play-zm.ps1 (tools\play-zm.ps1)
  [int]$Minutes = 8,
  [switch]$SeriesX,
  [string]$Env = '',                                       # extra 'NAME=value;...', after the base set (they override it)
  [string]$CacheDir = 'D:\RyukiCache',                     # the shared persistent cache of this base ('' : the game's default)
  [string]$PipelinesFrom = ''                              # a folder of pipeline files to start from (A/B pairs)
)
$ErrorActionPreference = 'Stop'
$inv = [Globalization.CultureInfo]::InvariantCulture

$out = Join-Path $RunDir (Join-Path 'runs' $Tag)
# Refuse an output folder inside a VIctory source tree.
$probe = $out
while ($probe) {
  if (Test-Path (Join-Path $probe '.victory-root')) { throw "refusing to write inside a source tree: $probe" }
  $parent = Split-Path $probe -Parent
  if ($parent -eq $probe) { break }
  $probe = $parent
}
if (Test-Path $out) { throw "$out exists; pick a new -Tag" }
New-Item -ItemType Directory -Force $out | Out-Null
if (Get-Process victory -ErrorAction SilentlyContinue) { throw 'victory.exe is already running' }
foreach ($f in 'victory.exe', 'play-zm.ps1') {
  if (-not (Test-Path (Join-Path $RunDir $f))) { throw "missing $f in $RunDir" }
}

# The base set (perf/ryuki-base): RYUKI-7900XT's scripts\play.ps1 set, non-Safe, with its -RX7900XT block, as run in
# ryuki-7900xt-2 (the baseline to beat), plus AUTO_A and FRAME_LOG. tools\play-zm.ps1 clears every other VICTORY_*.
$envs = 'VICTORY_TEXTURE_NO_WAIT=1;VICTORY_RELAY=2;VICTORY_WIDE_BACK=1;VICTORY_CARD_REHASH_RUNS=1;VICTORY_JOIN_COPIES=1;' +
  'VICTORY_INDIRECT_WINDOW=1;VICTORY_RELAY_COPY=1;VICTORY_CARD_STEPS=2;VICTORY_INDIRECT_BATCH=2;VICTORY_MAP_THREADS=1;' +
  'VICTORY_CARD_AWAKE=1;VICTORY_SHOW_AFTER=1;VICTORY_AMBIENT=0.8;VICTORY_D3D12_DRED=light;VICTORY_SKIP_PIPELINES=none;' +
  'VICTORY_THIN=1;VICTORY_UPLOAD_AHEAD=1;VICTORY_CARD_BUFFERS_MIN_MB=1;VICTORY_CARD_BUFFERS_MB=1536;VICTORY_ROOT_WINDOW_MB=12;' +
  'VICTORY_WINDOW_KB=1024;VICTORY_TEXTURE_STAGE_MS=80;VICTORY_INPLACE=1;VICTORY_INPLACE_MB=3072;VICTORY_PIPELINE_BOOK=1;' +
  'VICTORY_ASK_EARLY=2;VICTORY_HEAP_SYNC_EARLY=1;VICTORY_JOIN_PARTS=16;VICTORY_JOIN_LISTS=96;VICTORY_TITLE_PRIORITIES=1;' +
  'VICTORY_THIN_THREADS=4;VICTORY_UNDER_THREADS=3;VICTORY_LAND_THREADS=3;VICTORY_POOL_DISCARD=1;VICTORY_FILL_TITLE=1;' +
  'VICTORY_PARTIAL_DELTA=1;VICTORY_CARD_WINDOWS_MB=0;VICTORY_AUTO_A=150;VICTORY_FRAME_LOG=1'
if ($Env) { $envs = "$envs;$Env" }

$repo = Split-Path $PSScriptRoot -Parent
$sha = (& git -C $repo rev-parse --short HEAD 2>$null)
$exeHash = (Get-FileHash (Join-Path $RunDir 'victory.exe') -Algorithm SHA256).Hash
$driver = (& nvidia-smi --query-gpu=name,driver_version --format=csv,noheader 2>$null)
@(
  "tag: $Tag"
  "date: $((Get-Date).ToString('s'))"
  "repo commit: $sha"
  "victory.exe sha256: $exeHash"
  "gpu: $driver"
  "mode: $(if ($SeriesX) { 'series-x' } else { 'launcher default' })"
  "minutes: $Minutes"
  "env: $envs"
) | Set-Content (Join-Path $out 'run.txt')

# The shared cache, the pipeline state put back for an A/B pair, and the state this run starts from.
if ($CacheDir) {
  $env:VICTORY_CACHE_DIR = $CacheDir
  $pipes = Join-Path $CacheDir 'pipelines'
  New-Item -ItemType Directory -Force $pipes | Out-Null
  if ($PipelinesFrom) {
    if (-not (Test-Path (Join-Path $PipelinesFrom 'host-pipelines.bin'))) { throw "no host-pipelines.bin in $PipelinesFrom" }
    Get-ChildItem $pipes -File | Remove-Item -Force
    Copy-Item (Join-Path $PipelinesFrom '*') $pipes -Force
  }
  $start = Join-Path $out 'pipelines-start'
  New-Item -ItemType Directory -Force $start | Out-Null
  Copy-Item (Join-Path $pipes '*') $start -Force -ErrorAction SilentlyContinue
  $shaderFiles = @(Get-ChildItem (Join-Path $CacheDir 'shaders') -Recurse -File -ErrorAction SilentlyContinue).Count
  $lines = @("cache dir: $CacheDir", "pipelines put back from: $(if ($PipelinesFrom) { $PipelinesFrom } else { '-' })", "shader cache files at start: $shaderFiles")
  foreach ($f in Get-ChildItem $start -File) { $lines += "pipelines-start $($f.Name): $($f.Length) bytes, sha256 $((Get-FileHash $f.FullName -Algorithm SHA256).Hash)" }
  $lines | Add-Content (Join-Path $out 'run.txt')
}

$env:VICTORY_FRAMETIME_DUMP = Join-Path $out 'frametime.csv'
if (-not $env:VICTORY_LOG) { $env:VICTORY_LOG = 'victory_gpu=info,victory_loader=info,warn' }

$mw = Start-Process powershell -WindowStyle Hidden -PassThru -ArgumentList @(
  '-ExecutionPolicy', 'Bypass', '-File', "`"$(Join-Path $PSScriptRoot 'memwatch.ps1')`"", '-Out', "`"$(Join-Path $out 'memwatch.csv')`"")

$argv = @('-ExecutionPolicy', 'Bypass', '-File', "`"$(Join-Path $RunDir 'play-zm.ps1')`"",
  '-Game', "`"$Game`"", '-Stats', '-Tag', $Tag, '-Env', "`"$envs`"")
if ($SeriesX) { $argv += '-SeriesX' }
$launcher = Start-Process powershell -PassThru -WorkingDirectory $RunDir -ArgumentList $argv

$deadline = (Get-Date).AddMinutes(3)
while (-not (Get-Process victory -ErrorAction SilentlyContinue)) {
  if ((Get-Date) -gt $deadline -or $launcher.HasExited) { throw 'victory.exe did not start' }
  Start-Sleep 1
}
$started = Get-Date
"started $($started.ToString('T')); stopping after $Minutes min"
$stop = $started.AddMinutes($Minutes)
$crashed = $false
while ((Get-Date) -lt $stop) {
  if (-not (Get-Process victory -ErrorAction SilentlyContinue)) { $crashed = $true; break }
  Start-Sleep 5
}
$ranFor = ((Get-Date) - $started).TotalMinutes
Get-Process victory -ErrorAction SilentlyContinue | Stop-Process -Force
$launcher.WaitForExit(30000) | Out-Null
$mw.WaitForExit(15000) | Out-Null
foreach ($f in "stats$Tag.log", "stats$Tag.log.out") {
  $p = Join-Path $RunDir $f
  if (Test-Path $p) { Move-Item $p $out }
}

# ---- summary ----
$s = New-Object System.Collections.Generic.List[string]
$s.Add("run: $Tag  ($([math]::Round($ranFor, 1)) min$(if ($crashed) { ', EXITED EARLY' }))")
$csv = Join-Path $out 'frametime.csv'
if (Test-Path $csv) {
  $rows = Get-Content $csv | Where-Object { $_ -and -not $_.StartsWith('#') } | ConvertFrom-Csv
  $rows = @($rows | Where-Object { [double]::Parse($_.frames, $inv) -gt 0 })
  # est_latency_ms: input age + present-to-display, two means over different frames (not frame
  # correlated); kept for older exes. With bef3684 or later, read input_to_display_ms and
  # input_to_display_pipelined_ms instead.
  foreach ($row in $rows) {
    $a = 0.0; $d = 0.0
    $est = 'NaN'
    if ($null -ne $row.input_age_ms -and [double]::TryParse($row.input_age_ms, [Globalization.NumberStyles]::Float, $inv, [ref]$a) -and
        [double]::TryParse($row.present_to_display_ms, [Globalization.NumberStyles]::Float, $inv, [ref]$d) -and
        -not [double]::IsNaN($a) -and -not [double]::IsNaN($d)) { $est = ($a + $d).ToString($inv) }
    $row | Add-Member -NotePropertyName est_latency_ms -NotePropertyValue $est
  }
  if ($rows.Count -gt 0) {
    function Stat([object[]]$r, [string]$col) {
      # Columns an older victory.exe does not write, and NaN (nothing measured), are skipped.
      $v = @($r | ForEach-Object {
          $x = 0.0
          if ($null -ne $_.$col -and [double]::TryParse($_.$col, [Globalization.NumberStyles]::Float, $inv, [ref]$x) -and -not [double]::IsNaN($x)) { $x }
        })
      if ($v.Count -eq 0) { return 'n/a' }
      $sorted = $v | Sort-Object
      $avg = ($v | Measure-Object -Average).Average
      $p50 = $sorted[[int][math]::Floor(0.5 * ($sorted.Count - 1))]
      $p95 = $sorted[[int][math]::Floor(0.95 * ($sorted.Count - 1))]
      [string]::Format($inv, 'avg {0,8:F1}  p50 {1,8:F1}  p95 {2,8:F1}  max {3,8:F1}', $avg, $p50, $p95, $sorted[-1])
    }
    # The last half of the run: past boot, menus and the first streaming.
    $late = @($rows | Select-Object -Last ([math]::Max(1, [int]($rows.Count / 2))))
    foreach ($part in @(@('all rows', $rows), @('last half', $late))) {
      $r = $part[1]
      $frames = ($r | ForEach-Object { [double]::Parse($_.frames, $inv) } | Measure-Object -Sum).Sum
      # The dump's dropped column is per frame (host.rs divides by the interval's frames):
      # the interval's count is dropped * frames.
      $dropped = ($r | ForEach-Object { [double]::Parse($_.dropped, $inv) * [double]::Parse($_.frames, $inv) } | Measure-Object -Sum).Sum
      $s.Add('')
      $s.Add(("== {0}: {1} intervals, {2} frames, dropped draws {3:F0} ({4:F1}/frame)" -f $part[0], $r.Count, $frames, $dropped, ($dropped / [math]::Max(1, $frames))))
      foreach ($c in 'fps', 'ms_per_frame', 'frame_ms_max', 'cpu_prepare_ms', 'gpu_ms', 'gpu_pct', 'copies_ms',
        'textures_ms', 'copyback_ms', 'heap_ms', 'texture_refresh_ms', 'card_wait_ms', 'ram_mb', 'cpu_pct',
        'input_age_ms', 'input_age_ms_max', 'present_to_display_ms', 'queued_presents', 'est_latency_ms',
        'title_write_ms', 'title_write_calls', 'title_write_mb', 'title_read_ms', 'title_read_calls', 'title_read_mb', 'guards_ms', 'guards_calls',
        'input_to_display_ms', 'input_to_display_pipelined_ms', 'refresh_ms') {
        $s.Add(('{0,-20} {1}' -f $c, (Stat $r $c)))
      }
    }
  } else { $s.Add('frametime.csv has no frames') }
} else { $s.Add('no frametime.csv') }

$mem = Join-Path $out 'memwatch.csv'
if (Test-Path $mem) {
  $m = @(Import-Csv $mem)
  if ($m.Count) {
    $s.Add('')
    foreach ($c in 'private_gb', 'commit_free_gb', 'hard_faults_per_s', 'vram_used_gb') {
      $v = $m | ForEach-Object { [double]::Parse($_.$c, $inv) } | Measure-Object -Maximum -Minimum -Average
      $s.Add([string]::Format($inv, '{0,-20} min {1,8:F2}  avg {2,8:F2}  max {3,8:F2}', $c, $v.Minimum, $v.Average, $v.Maximum))
    }
  }
}

$log = Join-Path $out "stats$Tag.log"
if (Test-Path $log) {
  $s.Add('')
  $s.Add('log markers:')
  foreach ($pat in 'console CPU instructions emulated', 'removed', 'mesh', 'upload heap', 'panic', 'presenting to a window',
    'host pipeline library saved', 'dstorage: last', 'shader writes looked for on the CPU', "host copies in the card's memory", 'no card copy for a title buffer') {
    $hit = Select-String -Path $log -SimpleMatch $pat | Select-Object -Last 1
    $count = @(Select-String -Path $log -SimpleMatch $pat).Count
    if ($hit) { $s.Add(("  [{0}] x{1}: {2}" -f $pat, $count, $hit.Line.Trim().Substring(0, [math]::Min(300, $hit.Line.Trim().Length)))) }
  }
  # The cache state the run started from: runs are comparable only when these match.
  $s.Add('')
  $s.Add('cache state at start (compare these before comparing runs):')
  foreach ($pat in 'host pipeline library loaded', 'title pipelines to start early', 'shaders from the cache and translated so far') {
    $hit = Select-String -Path $log -SimpleMatch $pat | Select-Object -First 1
    if ($hit) { $s.Add(("  [{0}]: {1}" -f $pat, $hit.Line.Trim().Substring(0, [math]::Min(300, $hit.Line.Trim().Length)))) } else { $s.Add("  [$pat]: not found") }
  }
}
$s.Add('')
$s.Add('latency: input_to_display_ms (no title pipelining) .. input_to_display_pipelined_ms (one frame of it) bound input-to-photon; scan-out and the panel add the rest. n/a: this victory.exe has no such columns')
$s | Set-Content (Join-Path $out 'summary.txt')
$s
