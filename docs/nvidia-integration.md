# VIctory-NVIDIA integration and Leonida testing

This branch selectively integrates compatible fixes from
[VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA), reviewed at
`d12eb1b`. It preserves Neptune's renderer, translated-shader fingerprint,
streaming defaults, measurement tools, and opt-in visual experiments. Claude's
`1b2d872` descriptor-table census is merged without rewriting shared history.

## Changes selected

| Upstream change | Result in Neptune | Reason |
| --- | --- | --- |
| [PR 28](https://github.com/trustno1-coder/VIctory-NVIDIA/pull/28), `dc6dc87` | Ported | Dynamic slots carry their allocating host heap's identity. A stale command list cannot release slots into a replacement heap at the same title address. |
| [PR 24](https://github.com/trustno1-coder/VIctory-NVIDIA/pull/24), `7c04c61` | Ported | RAW SRV/UAV ranges are bounded by the actual buffer, retaining 64-bit offsets and rejecting invalid starts. Counts are included in existing telemetry. `VICTORY_RAW_VIEW_CLAMP=0` retains the old behavior for diagnosis. |
| [PR 23](https://github.com/trustno1-coder/VIctory-NVIDIA/pull/23), `40219ce` | Ported | BC7 rotation applies only to modes 4 and 5. Other modes ignore the unrelated control bits. |
| [PR 21](https://github.com/trustno1-coder/VIctory-NVIDIA/pull/21), `18a8dc2` | Ported | Offline shader scanning hashes exactly the embedded DXBC container, rather than its carrier's suffix. Warm-up keys can match runtime keys. |

The source patches and their regressions are adapted from the upstream GPL
fork, including work by wike1701, CuteBooty, fxceless and Yusuf Al-Khawaldeh
(the linked pull requests retain the full provenance). The only port conflict joined
the incoming RAW-range tests with our existing colour-view tests; both sets
remain. No change to shader emission or its cache fingerprint is included.
These are correctness and warm-up fixes; an FPS or visual improvement must
be established separately by measurements.

## Changes requiring separate integration

The upstream tree is based on foxhound. At review time it diverged from
Neptune by 785 upstream and 55 local commits, with 144 files differing.
Replacing its entire tree would remove Neptune telemetry, memory paths and
shader lowering code. That replacement is not part of this selective merge.

| Area | Decision |
| --- | --- |
| RTX 40/50 frame generation and multi-frame generation | Not enabled on this RTX 3060; retain the existing native presentation path. |
| Streamline/DLSS, settings menu and launcher | Deferred as a separate optional feature with runtime capability checks and separately supplied NVIDIA binaries. |
| Wave/thread ticket lowering (`d12eb1b`) | Deferred: built against another shader-lowering implementation. Requires dedicated shader/GPU regressions and an isolated warmed cache. |
| GPU copies, heap synchronization, descriptor-pool and queue redesigns | Deferred: overlap Neptune's existing memory and table work. Compare end-to-end implementations before selecting a new renderer base. |
| Helper-thread priority (`b98279b`) | Candidate for a separate controlled CPU-latency A/B, rather than mixing scheduling changes into the correctness test. |
| Ambient magenta/blue probe suppression (`3f60eee`) | Not adopted as a correctness fix: colour thresholds can also suppress valid light; requires a targeted scene comparison. |
| Synthetic specular/indirect lighting and water-pass skips | Not enabled by default. They change rendering and need scene-specific visual checks. |
| DualSense/window/input additions | Independent functionality, outside this rendering/performance integration. |

## Leonida Test Lab

Use [Leonida Test Lab](https://github.com/SuperPlasmaPanda/Leonida-Test-Lab)
for fixed-save, PresentMon measurements and alternating A/B runs. Its
[agent guide](https://github.com/SuperPlasmaPanda/Leonida-Test-Lab/blob/main/AGENTS.md)
documents the full API. The portable v1.0 ZIP has SHA-256
`64938df86feca8972b856206cabf8b61e7400af64618280006e7467c61d09fce`.
Keep the program, results, saves, caches and game files outside this source tree.

The local installation is under `Documents\Leonida-Test-Lab-portable\Leonida
Test Lab`. `tools/leonida.ps1` calls its agent interface using an argument list,
avoiding PowerShell's native JSON quoting problems:

```powershell
pwsh -File tools/leonida.ps1 -Tool lab_status
pwsh -File tools/leonida.ps1 -Tool tools
pwsh -File tools/leonida.ps1 -Tool list_builds
pwsh -File tools/leonida.ps1 -Tool queue_benchmark -InputFile C:\Tests\benchmark.json
pwsh -File tools/leonida.ps1 -Tool wait_for_runs -InputFile C:\Tests\wait.json
pwsh -File tools/leonida.ps1 -Tool compare -InputFile C:\Tests\comparison.json
```

Use `-Lab <path-to-exe>` or `LEONIDA_LAB_EXE` for another installation. PowerShell 7 is required. The
JSON file contains the arguments shown by `agent tools`; for example:

```json
{"build":"neptune-nvidia","name":"nvidia-check","console":"series-s","runs":2,"warmup":true,"compile":false,"launcher":false,"why":"Compare the selective NVIDIA fixes with the preserved baseline"}
```

Apply the **same** Neptune performance settings to both builds through the
API's `settings` object. Keep FSR, BVH/RT and `VICTORY_DEPTH_PLANE_INLINE` off
for the initial comparison. Do not supply the old `VICTORY_AUTO_INPUT`
sequence: Leonida owns the benchmark save and menu automation. Do not modify
its benchmark save, personal save or internal results directly.

Register immutable baseline/candidate executables in distinct build folders.
Seed their separate caches from copies of the same compatible shader and
pipeline cache. Do not point both builds at a shared writable test cache, and
do not delete `D:\RyukiCache`. Record executable hashes and starting pipeline
hashes before testing. A warm-up is excluded from the leaderboard. After
initial successful runs, use `fair_ab_test` for an alternating A/B series and
`what_differs` to compare the gap with run-to-run noise. Check its screenshots
and warnings as well as FPS; fixed-time fallback is not proof of scene matching.

Only one agent may hold the shared RUN claim. While Leonida benchmarks, no
other game, warm-up, build or GPU test may run. The window must remain open.
The first benchmark needs the user's Windows permission for PresentMon's
helper; the agent cannot approve that security prompt. Normal runs keep the
game unprivileged; Tracy is a separate profiling option.

For an MCP client, the same installation supports:

```toml
[mcp_servers.leonida-test-lab]
command = 'C:\path\to\Leonida Test Lab.exe'
args = ["agent", "mcp"]
```

The command-line interface works immediately without changing global Codex
configuration or restarting the current chat. Results and final adoption
decisions belong in the external shared review log.
