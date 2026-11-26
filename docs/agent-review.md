# Agent co-work protocol

Two agents work on this fork at the same time:

* **Builder** — makes the concrete frame-rate and latency improvements on
  branch `perf/full-parity`, one change per commit, following the full-parity
  plan adapted to this fork.
* **Reviewer** — continuously reviews every builder commit, and also improves
  the existing code, on its own branch `review/improvements`.

Once there are concrete, reviewed gains, the work becomes a public fork of
Neptune VI. Until then everything stays in the local review remote.

## Target

* **NVIDIA only.** AMD is out of scope: no AMD-specific paths, no AMD testing,
  no work to keep AMD-only behaviour alive. Generic D3D12 code that already
  works on AMD may stay, but it is never a reason to hold back an NVIDIA path.
* **Machine:** NVIDIA GeForce RTX 3060 12 GB (Ampere), driver 610.88,
  Windows 11. Installed RAM and the ReBAR state are recorded in
  `docs/fork-profile.md`.
* **Goals:** higher and steadier frame rate, lower input-to-photon latency,
  no new dropped draws, no device removals, no visual regressions.

### Map the title's D3D12X calls to NVIDIA's own paths

The game is written against D3D12X, the Xbox flavour of D3D12. For each
D3D12X call or console feature the translator emulates, pick the fastest
native path that this RTX 3060 and driver actually support:

1. **Standard D3D12 features the driver exposes.** Check them at runtime, and
   check each one before using it: enhanced barriers, GPU upload heaps
   (ReBAR), mesh shaders, DXR 1.1 / inline `RayQuery`, sampler feedback,
   `ExecuteIndirect` with the right command signatures, and shader model 6.6+
   features.
2. **NVIDIA extensions through NVAPI.** Use them where D3D12 has no
   equivalent. NVAPI is loaded at run time from the driver's `nvapi64.dll`,
   and no NVIDIA binary is ever committed. Candidates, in priority order:
   * **Reflex low-latency mode.** Use `NvAPI_D3D_SetSleepMode`,
     `NvAPI_D3D_Sleep` and `NvAPI_D3D_SetLatencyMarker`. This is the main
     latency lever.
   * **NVAPI D3D12 pipeline and shader extensions.** Use them where they
     replace an emulated console behaviour.
   * **Ada-only features (Shader Execution Reordering, opacity
     micromaps).** These are no-ops on Ampere, so do not build on them for
     this machine.
3. Every NVIDIA-specific path:
   * has a `VICTORY_*` switch;
   * logs when it is active and when it falls back;
   * falls back cleanly when NVAPI or a feature is missing;
   * keeps the invariant that a GPU address is a CPU address.

Any bindings we write ourselves must stay license-compatible with GPL-3.0. The
NVAPI SDK headers are MIT.

## Repositories and files

| What | Where |
|---|---|
| Builder's working copy | `C:\Users\eloit\Documents\GitRepository\NeptuneFork` |
| Reviewer's working copy | `C:\Users\eloit\Documents\GitRepository\NeptuneFork-reviewer` |
| Shared local remote (bare) | `C:\Users\eloit\Documents\GitRepository\NeptuneFork-review.git` |
| Upstream (read-only, never pushed to) | `https://github.com/zm0kiemedia/Neptune_VI` |
| Review log | `C:\Users\eloit\Documents\GitRepository\NeptuneFork-review-log.md` |
| File claims | `C:\Users\eloit\Documents\GitRepository\NeptuneFork-claims.md` |
| Plan | `C:\Users\eloit\Downloads\VIctory-full-parity.md` |
| Game dump | `C:\Users\eloit\Downloads\mondump`, `C:\Users\eloit\Downloads\allo\game_scarlett_master.exe` |

The plan's Fork Profile (Rule 2) goes in `docs/fork-profile.md`. The game dump
is read at run time only and is never copied into either repository.

The log, the claims file and the game dump are all outside the repository.

Branches on the shared remote:

* `main` is untouched upstream. The tag `baseline-7af0fa5` marks it.
* `perf/full-parity` is the builder's branch. Only the builder pushes here.
* `review/improvements` is the reviewer's branch. Only the reviewer pushes
  here. It holds fixes to builder commits and improvements to existing code.

## Avoiding collisions

* **Claim files before editing them.** Before editing, each agent adds a line
  to `NeptuneFork-claims.md`:
  `builder|reviewer — <files or module> — <task> — <date time>`.
  It removes the line after pushing. Neither agent edits a file the other has
  claimed. If you need a file the other agent holds, write a note in the claims
  file and work on something else.
* **Merge, don't rewrite history.** Never force-push or rebase a shared
  branch. Each agent merges the other's branch:
  * The builder runs `git merge review/improvements` at the start of every
    task.
  * The reviewer runs `git merge perf/full-parity` before starting a new
    improvement.
* **Every pushed commit must pass the gate.** That means:
  * `cargo xtask policy`, `cargo fmt --check` and clippy (`-D warnings`)
    pass;
  * `cargo test --workspace` passes;
  * `cargo build --release -p victory` succeeds.

  Do not push red.

  **Upstream is red at `baseline-7af0fa5` (found 2026-11-25).** Until the
  reviewer has fixed that, the gate is "nothing new" instead:
  * `cargo build --release -p victory` and `cargo xtask policy` pass;
  * `cargo clippy -p <crate> --no-deps` reports nothing in the lines the
    commit touched;
  * the commit does not reformat code it did not change.

  What is red upstream:
  * The `victory-gpu` test target does not compile: E0061 at
    `descriptor/host.rs:3662-3666`, and E0308/E0063 at `shadow.rs:4661`.
  * Clippy reports errors in `victory-formats` (`texture.rs:1050`) and about
    ten in `victory-gpu`.
  * `cargo fmt --check` fails on existing files.

  **The reviewer's first improvement:** make `cargo test --workspace`
  compile and pass, then clippy, then fmt, each as its own commit on
  `review/improvements`. After that, the full gate applies again.

## Reviewer setup (once)

```powershell
git clone -b review/improvements C:\Users\eloit\Documents\GitRepository\NeptuneFork-review.git C:\Users\eloit\Documents\GitRepository\NeptuneFork-reviewer
```

```powershell
cd C:\Users\eloit\Documents\GitRepository\NeptuneFork-reviewer; git config core.hooksPath .githooks
```

## Reviewer loop (continuous)

1. Run `git fetch origin`. Find builder commits you have not reviewed yet:
   `git log --oneline <last-reviewed>..origin/perf/full-parity`.
2. For each new builder commit, oldest first:
   1. Read it with `git show <sha>`.
   2. Check it out detached and run the gate commands above.
   3. Review it against the checklist below.
3. Write a verdict block in the review log:

   ```markdown
   ## <sha> — <subject>
   Verdict: APPROVE | REQUEST CHANGES | BLOCK
   Gate: pass | <failing command + output>
   Findings:
   - [blocker|major|minor|nit] <file>:<line> — <problem> — <fix>
   Fixed by reviewer in: <sha on review/improvements> | —
   Safe to run on the game: yes | no (why)
   ```

4. You may fix a finding yourself on `review/improvements`. Claim the file
   first, and say which builder sha you fixed in the commit message.
5. Between builder commits, improve existing code on `review/improvements`.
   * Focus on hot paths: the submit step, memory copies, heap sync, write
     watch, texture upload and pipeline creation.
   * Also fix correctness problems, dead code and missing tests.
   * Keep each improvement to one commit and one purpose.
   * Write a log entry for each one, marked `Reviewer change` and including
     the gate result.
6. Never push to `perf/full-parity` or `upstream`.

### Review checklist

* **Scope.** The commit has one purpose, and its message names the plan task
  or the reason.
* **Asset policy.** The diff contains no game bytes, dumps, captures, shader
  dumps, game logs or derived data. Anything written at run time goes through
  `victory_core::ensure_outside_repo`.
* **NVIDIA path.** The feature is probed before use. The path has a switch and
  a logged fallback. No NVIDIA binaries are committed. The path has no
  dependency on Ada-only features.
* **Fork adaptation.** The task's state was recorded in
  `docs/fork-profile.md` before the code was written. Working code was
  verified, not rewritten.
* **Plan "Review Focus" risks** (check the ones the commit touches):
  * A/B runs align on scene and shot marks, not on the wall clock.
  * A title CPU write during an in-flight copy-back wins.
  * No allocator or slot is reused before its fence completes.
  * Metrics never force a GPU sync.
  * Output under `.victory-root` is refused.
  * No memory is freed before the fence of its last use.
  * Placed textures are freed only on the title's own free or remap.
  * The write-watch fallback is exercised.
  * DXR structures are counted in the budget.
  * No query readback happens inside a submission.
* **Performance claims.** Every speed-up names its measurement: the
  `-Stats` log, the overlay, or the Stage 0 harness. If it is not measured
  yet, the commit says so.

## Builder loop

1. Run `git fetch review` and `git merge review/review/improvements`. Read new
   review-log entries and fix every `REQUEST CHANGES` or `BLOCK` first, in new
   commits.
2. Claim the files, make one change, pass the gate, commit and run
   `git push review perf/full-parity`. Release the claim.
3. Tell the user that the commit is ready for review. Only run it on the game
   once its verdict says `Safe to run on the game: yes`.
4. Never push to `upstream`. The public fork is created only when the user
   says the gains are concrete.

## Game test runs (reviewer's job)

The reviewer runs the game on the user's PC to measure each approved builder
commit. The builder keeps building meanwhile, except while a run is live.

* **Run lock.** Before launching, write
  `RUN — reviewer — <tag> — <time>` at the top of `NeptuneFork-claims.md`,
  and remove the line afterwards. While that line is there, neither agent runs
  `cargo build`, `cargo test` or anything else heavy, because the game is
  CPU-bound and the numbers would be wrong.
* **Only approved commits.** Run only commits whose verdict says
  `Safe to run on the game: yes`.
* **Build what you measure.** Check out the commit in your clone and run
  `cargo build --release -p victory`. Then copy `target\release\victory.exe`
  and `tools\play-zm.ps1` into `C:\Users\eloit\Documents\NeptuneRun-ryuki`.
* **Translate shaders when needed.** If the commit changes `victory-shader`
  or `victory-pipeline` code or the translator's switches, translate the
  shaders again before measuring:

  ```powershell
  $env:VICTORY_CACHE_DIR='D:\RyukiCache'; $env:VICTORY_GAME_DIR='C:\Users\eloit\Downloads\mondump'; C:\Users\eloit\Documents\NeptuneRun-ryuki\victory.exe warm
  ```

* **Measure with the repository's tool**, using the same arguments as the
  baseline:

  ```powershell
  powershell -ExecutionPolicy Bypass -File <your clone>\tools\measure.ps1 -Tag <short-sha> -SeriesX -Minutes 8
  ```

  It writes `C:\Users\eloit\Documents\NeptuneRun-ryuki\runs\<tag>\`, containing
  `summary.txt`, `frametime.csv`, `memwatch.csv`, the stats log,
  `run.txt` and `pipelines-start\` (the pipeline state the run began from).
* **One shared persistent cache: `D:\RyukiCache`** (set by measure.ps1
  as `VICTORY_CACHE_DIR`; use it for every warm and run, from any agent).
  It is outside `%LOCALAPPDATA%` because an agent running inside a packaged
  app has `%LOCALAPPDATA%` writes redirected into its own sandbox. Every run
  adds to it: newly translated shaders, and the pipeline library and
  early-pipeline list. Do not delete or reset it. For an A/B pair, start
  the second run from the first run's state:
  `-PipelinesFrom C:\Users\eloit\Documents\NeptuneRun-ryuki\runs\<first tag>\pipelines-start`.
  base2's warm pipeline state is the seed (also in
  `runs\base2-pagefile16-e24530c-181714\pipeline-cache-start`).
* **Compare against the baseline** in `runs\base\summary.txt`. Use the
  "last half" block for fps, `ms_per_frame`, the p95 frame time and the
  prepare/GPU/copy-back split, and also compare peak memory and the log
  markers.
* **Record the result.** Add a `Run <tag>` block to the review log with:
  * the summary lines that changed;
  * any device removal, panic or early exit;
  * your judgement: `better` / `same` / `worse` / `broken`.

  A `worse` or `broken` result counts as a `REQUEST CHANGES` on that commit.
* **Leave the game alone during a run.** Auto-A taps through the start
  screens. Do not move or click the game window while it runs.


## New base (2026-11-26): perf/ryuki-base

The user rebased the fork onto RYUKI-7900XT (head 2f546ea) after the comparison runs (ryuki-7900xt-2: 6.8 fps in its
last 2 minutes against 3.7 for our best old-base run). `perf/full-parity` is frozen; `perf/ryuki-base` is the
integration branch (Claude builder); Codex works on `codex/framerate-ryuki` made from it. Our own work is ported onto
it, each port marked `(Neptune port)` in the code: the frametime dump (latency columns, copy-back split), the NVIDIA
present path (tearing, frame-latency waitable, Alt+Enter off). RYUKI already emulates insertq/extrq on a trap and has
its own hang watch (`VICTORY_HANG_WATCH_S`), so those of ours were not ported.

Runs on this base: `tools\measure.ps1` (defaults: run dir `C:\Users\eloit\Documents\NeptuneRun-ryuki`, cache
`D:\RyukiCache`, the RYUKI play set as base env). The run dir needs the build's `victory.exe` (+pdb) and
`tools\play-zm.ps1` (a minimal launcher: it clears every other VICTORY_* and sets only the env it is given).
`-PipelinesFrom` of old-base runs does not apply (different pipeline files). Baseline to beat: ryuki-7900xt-2.
