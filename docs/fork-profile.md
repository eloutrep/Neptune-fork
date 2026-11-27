# Fork Profile — NeptuneFork (perf/full-parity)

Rule 2 of the full-parity plan. Filled 2026-11-25 by the builder. Values marked
**pending** come from the Stage 0 baseline run's log; nothing is guessed.

## Fork

| Item | Value | Source |
|---|---|---|
| Upstream | `zm0kiemedia/Neptune_VI` at `7af0fa5` (tag `baseline-7af0fa5`) | git |
| Toolchain | Rust 1.98.1, `x86_64-pc-windows-msvc`, edition 2024 | `rust-toolchain.toml` |
| Crates | gpu `victory-gpu` · shader `victory-shader`, `victory-pipeline` · loader `victory-loader`, `victory-pe` · hle `victory-hle` · core `victory-core` · formats `victory-formats` · game `victory-game` · app `apps/` | workspace |
| Status (README) | reaches gameplay; RT light not running (ambient pass stands in); frame dips while streaming; CPU side is the limit (submit step ~41 %, waiting for recording threads ~48 %, GPU busy 35 %) | `README.md` |
| Console modes | Series X (4K, `-SeriesX`) and Series S (720p → 1080p, needs a PC FidelityFX DLL) | `tools/play-zm.ps1` |
| Known build | the user's dump in `Downloads\mondump`; a second `game_scarlett_master.exe` in `Downloads\allo` (difference not yet identified) | user |
| Asset policy | `.victory-root` marker, `cargo xtask policy` in the pre-commit hook (`core.hooksPath=.githooks`) | `docs/asset-policy.md` |
| Diagnostics | `diagnostics` feature; `VICTORY_*` env vars; `-Stats`, `-Dred`, `VICTORY_FRAMETIME_DUMP`, `VICTORY_GPU_TIMING`, F10 overlay | source, README |
| Git, license | git, GPL-3.0-or-later | repo root |

## Machine (verification target)

| Item | Value | Consequence |
|---|---|---|
| GPU | NVIDIA GeForce RTX 3060, 12 GB, Ampere, driver 610.88, PCIe 3.0 x16 | NVIDIA-only target; Ada-only NVAPI features (SER, OMM) are no-ops |
| ReBAR | **off** (BAR1 = 256 MiB) | no GPU upload heaps; Task 2.9 runs as "switch off" (shadow-copy path). Turning ReBAR on in the BIOS is a user action that could unlock it. |
| CPU | Intel Core i7-10700F, 8 cores / 16 threads, Comet Lake, AVX2 | **conflict with README** (tuned on Ryzen 7 9800X3D): `CLZERO`, `MONITORX`, `MWAITX`, `INSERTQ` trap on this CPU. Neptune patches `clzero` loops and `mwaitx` waits in place after the first trap (`victory-loader/src/console_insn.rs`); single `clzero`/`insertq` still trap each time. The trap counters in the baseline log decide whether this is a hot spot. |
| RAM | 47.9 GB installed; commit limit 50.9 GB (pagefile 3 GB) | between the README's 32 GB and 64 GB profiles: run without `-Ram32` first; the commit ceiling is set from the baseline's plateau, with headroom under 50.9 GB |
| OS | Windows 11 Famille 10.0.26200 | no Agility SDK needed |
| VRAM budget | 12 GB card | the launcher is tuned for 16 GB and says to lower `VICTORY_CARD_WINDOWS_MB` (4096) and `VICTORY_CARD_BUFFERS_MB` (1536) below 16 GB; the baseline uses 3072 / 1024 |
| D3D12 caps: SM, mesh tier, DXR tier, enhanced barriers, GPU upload heap | **pending** (logged at device creation, `host.rs` mesh probe and GPU-upload-heap probe) | Tasks 3.5, 4.3–4.8 |
| Target | **pending the baseline**: higher steady fps and lower latency than baseline in the same scene and mode; no new dropped draws; no device removals | every gate |

## Conflicts to keep in mind

1. **Invariant "the title's code runs unchanged" is already broken upstream.**
   Neptune rewrites `clzero` loops and `mwaitx` waits in the title's code
   (`console_insn.rs`, `patch_clzero_loop`, `patch_wait`). We keep that as the
   fork's accepted design, not as permission for further code patching:
   any new patch of title code needs the user's approval.
2. **Hardware differs from the README's.** Intel instead of Ryzen, a 12 GB
   RTX 3060 instead of a 16 GB RTX 5070 Ti, and ReBAR off. Absolute fps
   figures from the README do not apply here.
3. **AMD is out of scope** (user decision, 2026-11-25). Plan items that exist
   only for AMD are skipped.

## Task state ledger (Rule 3a)

Stage-level first pass from source and `shortcut:` comments. Each row is refined
before the task starts.

| Task | State | Evidence | Action |
|---|---|---|---|
| 0.1 per-frame metrics | partial | overlay (`overlay.rs`), `-Stats` log, `VICTORY_FRAMETIME_DUMP` (`frametime.rs`), `VICTORY_GPU_TIMING` | add GPU wait / prepare / copy-back split per frame, without syncs |
| 0.prep CPU preparation phases | partial | release logs show total preparation, copies and textures; snapshot/watch/card planning time is not separately visible without diagnostics | add opt-in phase timing in release, preserving relay and queue behavior; no speed-up claim |
| 0.2–0.5 harness, CLI, repro metadata, compare | absent | no scene/shot marks or report compare | implement |
| 1.1–1.4 overlap, ring, deferred copy-back | implemented-unverified | `VICTORY_LATE_WAIT` stages 1–3, on by default through the relay (`VICTORY_RELAY=2` in the launcher), flights settled in `Host::settle`; `host.rs:4` comment still says "every submission is waited for" | verify with the baseline; measure the settle points |
| 1.5 cross-queue wait counter | absent | — | implement with Stage 0 counters |
| 2.1–2.3 residency, budget eviction | partial | `VICTORY_VRAM_IDLE_MS`, `VICTORY_LEVELS_ON_DEMAND`, sweep (`VICTORY_SWEEP`) | verify against 12 GB; check budget source |
| 2.buffer card-copy selection | partial | shadow.rs allocates first come under a 1024 MiB cap; recorded runs refuse large buffers and compare about 127 MB/frame in >=1 MiB CPU copies | add an opt-in large-buffer reservation within the existing total cap; frame-rate benefit unmeasured |
| 2.4–2.5 write watch, dirty ranges | implemented-unverified | write watch in use (README), `VICTORY_ASK_*`, `VICTORY_UNDER_WRITES_*` | verify fallback |
| 2.8 detile changed pages only | absent | `texture.rs:13` shortcut "a change detiles the whole texture" | candidate |
| 2.9 single copy on CPU-visible local memory | blocked | ReBAR off; probe exists (`host.rs` `GPUUploadHeapSupported`) | verify "switch off" |
| 3.1–3.2 host queries | absent | `list.rs` shortcut "no query runs on the host GPU; results are plausible values" | candidate |
| 3.3 pipelines before need | partial | `-Warm` shader cache, `VICTORY_PIPELINE_WAIT_MS` | measure first-frame stalls |
| 3.5 mesh path | pending caps | mesh probe in `host.rs` | verify |
| Stage 4 ray tracing | absent | ambient pass stands in (`ambient.rs`); `VICTORY_BVH_BUILDER` | later; DXR 1.1 on RTX 3060 |
| Stage 5 shader backend | partial | many `shortcut:` items in `victory-shader/src/emit/lower.rs` | after the baseline profile |

## NVIDIA-specific candidates (latency and frame rate)

| Candidate | Where | Why |
|---|---|---|
| Waitable swap chain + `SetMaximumFrameLatency(1)`, `DXGI_FEATURE_PRESENT_ALLOW_TEARING` | `host.rs` presenter (`CreateSwapChainForHwnd`, `Present(0, 0)`) | today: flip-discard, default frame latency (3 queued frames), no tearing flag. That adds queued-frame latency. |
| NVIDIA Reflex through NVAPI (`NvAPI_D3D_SetSleepMode`, `NvAPI_D3D_Sleep`, `NvAPI_D3D_SetLatencyMarker`) | new module in `victory-gpu`, called at the present and at the title's frame start | main input-latency lever on NVIDIA; falls back to the waitable swap chain when NVAPI is absent |
| Launcher tuned for 12 GB / 48 GB / Intel | `tools/play-zm.ps1` | the defaults target a 16 GB card |

## Baseline run (Stage 0, pending)

Planned for the unmodified fork, Series X path, same start and scene for every later A/B:

```powershell
.\play-zm.ps1 -Game 'C:\Users\eloit\Downloads\mondump\game_scarlett_master.exe' -SeriesX -Warm -Stats -Tag base -FrametimeDump -Env 'VICTORY_CARD_WINDOWS_MB=3072;VICTORY_CARD_BUFFERS_MB=1024'
```

Logs and CSVs stay outside the repository (next to the copied launcher).

## Translation and offload work (2026-11-25)

### Console CPU (Zen 2) → Intel

Static scan of the user's `game_scarlett_master.exe` (`.text`, both copies identical):

| Instruction | Sites | State |
|---|---|---|
| `clzero` loop | 6 | patched in place by Neptune (`patch_clzero_loop`) |
| `clzero` single | ~5 | emulated per execution (3 bytes: too short for a jump) |
| `monitorx` / `mwaitx` | 2 / 2 | patched in place by Neptune (`patch_wait`) |
| `insertq` (imm) | 19 | **translated to a native trampoline**, commit 3cd3947 (`patch_insertq`) |
| `rdpru` | 1 | emulated per execution; candidate if the counters show it hot |
| `rdpid`, `extrq` | 0 | — |

The log line "console CPU instructions emulated so far" gives the per-kind counts of a run.
The next CPU step is chosen from those counts.

### Console GPU (RDNA 2) → NVIDIA

The shader translator is already NVIDIA-aware upstream (`victory-shader/src/emit/lower.rs`):
console wave64 programs run as 32-lane NVIDIA waves where that is exact, else through an LDS
exchange or the paired-lane form. The warm run refused 5 of 25,753 shaders (1,061 s).
`VICTORY_WAVE_WHY=1` lists why a program keeps the slow forms. This is revisited once runs
show shader time on the GPU matters (GPU busy is ~35 % upstream: the CPU is the limit).

### CPU work that could go to the GPU — decision rules

| Work | Where | GPU-able? | Do it when the baseline shows |
|---|---|---|---|
| Texture detile | `victory-gpu/src/texture.rs` `Staging::detile` → `victory-formats` `Layout::walk` (render thread) | yes: raw upload + compute swizzle (HLSL via `D3DCompile`, as `ambient.rs`) | `textures_ms` ≥ ~10 % of `ms_per_frame` in the last-half summary |
| BCPack decode | `victory-hle/src/modules/dstorage.rs` → `victory-formats/src/bcpack.rs` (worker pool) | yes in principle (16 interleaved lanes by design); large | `bcpack_workers` near the worker count, or `staging_waits`/`waiting` high in the "dstorage: last 5 s" lines while frames dip |
| zlib inflate | `dstorage.rs` `inflate` (worker pool, zlib-rs) | no (serial format) | — (stays on the CPU) |

## Large-buffer reservation experiment (Codex, unmeasured)

`VICTORY_CARD_BUFFERS_LARGE_RESERVE_MB=256` leaves part of the existing
`VICTORY_CARD_BUFFERS_MB` cap available for buffers of at least 1 MiB.
With the baseline 1024 MiB cap, smaller card copies may collectively hold
768 MiB; all copies together still hold at most 1024 MiB. Large copies may
use the whole cap. The default reserve is 0, retaining first-come selection.
A reserve above the total cap is clamped to that cap. Windows, buffer minimum,
GPU budget thresholds and texture budgets are unchanged.

The recorded runs exhaust the cap while about 127 MB/frame of large buffers
remain on the CPU snapshot/compare path. This experiment changes selection,
not the copy/merge algorithm. Small copies refused by the reserve retain the
existing CPU fallback. Failed GPU allocations and buffer destruction return
both quotas. The refusal log reports total and small-copy occupancy.

Reviewer A/B: reserve 0 versus 256, same executable, cache seed and scene.
Compare CPU preparation, snapshot/compare bytes by size class, large-buffer
refusals, frame time, latency, dropped draws and textures. More small-buffer
CPU traffic or unused reserved capacity can erase any gain. No speed-up or
visual parity is claimed until the game runs have been reviewed.

## Release preparation attribution (Codex)

`VICTORY_PREP_TIMING=1` adds one optional log line alongside the normal frame
summary. It measures wall time on the submitting thread for write-watch and
merge work, deferred steps and refreshes, CPU snapshots, and card planning.
Measured settle time is excluded, as it is from the existing preparation total.
The copy/texture counters describe work inside these phases and must not be
added to them. Interval boundaries can split a submission across counter reads. Counters are
reset for each normal frame-summary interval (roughly one second). The phase
line is emitted about every five seconds and reports only the latest summary
interval, matching the nearby preparation total; it is not a five-second aggregate.

The switch defaults off. It adds timestamps and counter updates only when on,
and preserves the normal release build, relay, GPU queues and synchronization.
This is attribution for the remaining preparation cost, not a speed-up claim.
Request a run with `VICTORY_PREP_TIMING=1` and the other performance switches at
their control values before choosing another preparation optimization. Keep
`VICTORY_GPU_TIMING` unset because that diagnostic changes overlap behavior.

## RYUKI-base frame-rate task ledger (2026-11-26)

Base: RYUKI-7900XT 2f546ea plus Claude's 633d574, branch
`codex/framerate-ryuki`. Old Neptune experiments above are historical;
watch-index is stashed on the old base and is not ported here.

| Task | Existing state before implementation | Evidence | Action |
|---|---|---|---|
| Compilation overlap at THIN pipeline binding | partial: PSOs compile on workers, but THIN records bind calls without notifying those workers; unknown PSOs can start only when the translated draw asks for them | ryuki-7900xt-2 usual-frame samples: slow Present 211.5 ms / pipeline waits 494.7 ms versus fast 35.3 / 2.0; pipeline made/loaded framelog counters are unimplemented | opt-in asynchronous compilation hint at recording-time bind/reset; retain original readiness, budget, cache and shader semantics; runtime gain unmeasured |

NVIDIA compatibility audit: host wave sizes are probed and feed the existing
wave64-to-wave32/DXIL translator; AMD-native float shortcuts and oversized
indirect dispatch are vendor gated. This task advances existing NVIDIA-compatible
PSO compilation, without changing shader arithmetic or claiming a new ISA port.
Claude owns texture and commit-memory work on this base.

### Recording-time pipeline compilation experiment

`VICTORY_PIPELINE_BIND_AHEAD=1` hints compilation when a valid THIN recording
binds or resets with a pipeline. The default is off. Existing compiler workers
queue the work at EARLY priority; an actual draw can promote it to REQUESTED.
The hint does not set the pipeline's used bit, add it to the next-run early
book as a drawn pipeline, wait for compilation, or compile inline if workers
could not start. The recorded opcode and later draw/format/readiness checks
are retained. Shader DXIL, arithmetic, cache keys and wait budgets are unchanged.

A bound pipeline might never be drawn, or its eventual target formats might
require a variant. Speculative work can therefore consume extra memory and
compiler time. Test off/on with the same executable, D:\RyukiCache pipeline
seed and route. Compare pipeline waiting, time in Present, GPU idle time,
phase duration, commit headroom and dropped draws, not just the final FPS.
Runtime benefit is unmeasured. The tested RYUKI baseline reports NVIDIA host
waves min=32/max=32, selecting its existing NVIDIA-compatible wave lowering.

### Pipeline progress counters: state before correction

The RYUKI frame log's pipeline-made / pipeline-loaded slots are literal zeros,
although pipeline::library already maintains cumulative MADE / LOADED atomics.
This prevented the slow-phase investigation from distinguishing pipeline work
from a lack of compiler progress. Wire snapshots of those existing counters
into the existing frame delta/mean machinery. This is observability only,
not a new performance path or shader translation. No cache key/schema change.
The library MADE counter includes create attempts when no pipeline library is
available, and completed creations when one is available; interpret it with
library availability and error logs. LOADED counts successful cache loads.

Pipeline fields now retain two decimal places: a single event among the
64 usual frames is visible rather than rounding back to zero. A regression
covers that mean/formatting case. Counter reads remain unsynchronized telemetry;
workers completing between reads may fall on adjacent frame boundaries.

## Sampled colour views: lighting/material experiment (2026-11-26)

The user reports steady bright reflective patches on cloth and glitches on
metal. The screenshot is evidence of the defect, not proof of its cause.
One concrete candidate is the existing `descriptor::host::fits` shortcut:
for a typed texture it replaces a requested same-family SRV format with the
allocation's format. That can lose the requested linear/sRGB interpretation.

`VICTORY_TEXTURE_COLOR_VIEWS=trace` observes those requests without changing
allocations or views. The bounded INFO log names the resource format, requested
format and whether the requested interpretation was preserved. `=1` opts into
typeless allocations for sampled single-sample 2D RGBA8, BGRA8, BGRX8, BC1/2/3
and BC7 textures. Render targets, depth, unordered access, deny-SRV resources,
other dimensions and other numeric formats keep their existing allocation.
The host's format support is checked; unavailable support or failed typeless
creation falls back to the old typed path and is logged.

Omitted views recover the original typed format, full mip chain and full 2D
array. Explicit UNKNOWN-format views recover only that format and retain their
dimension, mip and array selection. Explicit linear or sRGB requests remain
distinct. The GPU regression reads the same RGBA bytes through both views:
128/255 is about 0.502 linearly and 0.216 after sRGB decoding; alpha stays
linear. A success readback marker is required before claiming the hardware
test ran; a no-host skip is explicitly reported.

The switch defaults off. This changes neither shader arithmetic nor exposure,
and leaves shader-cache fingerprint inputs untouched. Preserve D:\RyukiCache.
Validate actual in-game view coercions with trace mode, then compare `=1` in
the same scene with the same pipeline seed and tuned streaming settings
(`VICTORY_DSTORAGE_WORKERS=physical;VICTORY_DSTORAGE_OLDEST_FIRST=1`). No lighting
fix, visual-parity or performance gain is established by source review alone.

### Experimental same-list material-class synchronization

`VICTORY_DEPTH_PLANE_INLINE=1` synchronizes a depth texture's material-class
plane after a same-list twin write and before a graphics consumer draw.
Default is off. The old path defers the plane draw until command-list close;
a new GPU regression reproduced missed depth-EQUAL pixels before that flush.
The class conversion and shader-cache fingerprint remain unchanged.

The helper restores the consumer's depth/SRV resource state and graphics
targets, viewport, scissors and topology. Target snapshots own resource and
view descriptions, rather than retaining temporary descriptor-ring handles
or rereading mutable title descriptors. Both graphics/compute binding caches
are invalidated and graphics roots, tables and PSO rebound before the draw.
An originally empty target set explicitly unbinds the helper's depth target.
Unavailable helper pipelines retain the deferred fallback and log a warning.

Inline passes use unique shader-visible descriptor heaps retained by the
recording list through execution, avoiding overwrite of the old 256-slot ring.
Four hardware readback cases cover the inter-list control, same-list class
visibility, target/viewport/scissor restoration and a 257-slice stress case.
The same-list cases use a read-only DSV and combined depth/SRV resource state.
These fixtures directly
call the flush/restoration helpers; they do not exercise the complete title
descriptor-to-prepare_for path. Compute, copy and resolve consumers retain
their existing deferred behavior. PLANES[2] counts detected same-list uses,
including uses resolved by this experiment, rather than unresolved defects.
In-game reduction of flashing geometry or lighting artifacts is unproven.
Compare the same scene with Series S, FSR off, BVH/RT off and the existing
tuned storage settings; retain D:\RyukiCache across both runs.
