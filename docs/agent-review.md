# Agent review protocol

Two agents work on this fork:

* **Builder** — makes changes on branch `perf/full-parity`, one task per
  commit, following `VIctory-full-parity.md` (the full-parity plan) adapted to
  this fork. Goal: higher frame rate, lower latency, no regressions.
* **Reviewer** — reviews every commit the builder pushes **before** anything is
  tested on the game or merged.

No change is run against the game, and no next task is started, until the
reviewer has written a verdict for it.

## Repositories

| What | Where |
|---|---|
| Builder's working copy | `C:\Users\eloit\Documents\GitRepository\NeptuneFork` |
| Local review remote (bare) | `C:\Users\eloit\Documents\GitRepository\NeptuneFork-review.git` |
| Upstream (read-only, never pushed to) | `https://github.com/zm0kiemedia/Neptune_VI` |
| Review log (outside the repo) | `C:\Users\eloit\Documents\GitRepository\NeptuneFork-review-log.md` |
| Plan | `C:\Users\eloit\Downloads\VIctory-full-parity.md` |
| Game dump (never copied into the repo) | `C:\Users\eloit\Downloads\mondump` (full dump), `C:\Users\eloit\Downloads\allo\game_scarlett_master.exe` |

Branches and tags on the review remote:

* `main` — untouched upstream at `7af0fa5`; tag `baseline-7af0fa5` marks it.
* `perf/full-parity` — the builder's work. Every commit is one reviewable step.

## Reviewer setup (once)

```powershell
git clone C:\Users\eloit\Documents\GitRepository\NeptuneFork-review.git C:\Users\eloit\Documents\GitRepository\NeptuneFork-reviewer
cd C:\Users\eloit\Documents\GitRepository\NeptuneFork-reviewer
git config core.hooksPath .githooks
```

Use your own clone; do not edit the builder's working copy.

## Reviewer loop (every time the builder says a commit is ready)

1. Fetch and list what is new since your last verdict:

   ```powershell
   git fetch origin --tags
   git log --oneline <last-reviewed-sha>..origin/perf/full-parity
   ```

2. For each new commit, oldest first:

   ```powershell
   git show --stat <sha>
   git show <sha>
   ```

3. Check it out and verify it builds and tests clean:

   ```powershell
   git checkout --detach <sha>
   cargo xtask policy
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   cargo build --release -p victory
   ```

   Report the exact output of any failure. A test that needs the GPU or the
   dump and skips is fine; say which ones skipped.

4. Review against this checklist:

   * **Scope** — the commit does one plan task (or one Fork Profile step) and
     its message names it. No unrelated edits.
   * **Asset policy** — no game bytes, dumps, captures, shader dumps, logs from
     the game or derived data in the diff. Everything written at runtime goes
     through `victory_core::ensure_outside_repo`.
   * **Fork adaptation** — the task was classified (`absent` / `partial` /
     `implemented-unverified` / `verified`) in `docs/fork-profile.md` before
     code was written; working code was verified, not rewritten.
   * **Plan review focus** (section "Review Focus" of the plan), where the
     commit touches them:
     1. A/B runs align on scene/shot marks and a diagnostics clock, not wall time.
     2. A title CPU write during an in-flight copy-back wins over the GPU bytes.
     3. No command allocator / slot reused before its fence completes.
     4. Per-frame metrics are cheap and never force a GPU sync.
     5. Harness output under `.victory-root` is refused.
     6. No host memory released before the fence of its last use.
     7. Placed textures released only on the title's own free/remap.
     8. Write-watch path and its fallback are actually exercised.
     9. DXR structures are counted in the residency budget.
     10. No query readback inside a submission.
   * **Defaults** — new behaviour that could change output is behind a switch
     or proven safe; diagnostics switches only under the `diagnostics` feature.
   * **Latency/frame-rate claims** — any claim of a speed-up names the
     measurement (or says it is not measured yet). No parity claim without a
     recorded run.

5. Append a verdict to the review log, one block per commit:

   ```markdown
   ## <sha> — <commit subject>
   Verdict: APPROVE | REQUEST CHANGES | BLOCK
   Build/tests: <pass / failing command + output>
   Findings:
   - [severity: blocker|major|minor|nit] <file>:<line> — <problem> — <suggested fix>
   Safe to run on the game: yes | no (why)
   ```

6. Tell the user the verdict. Do not push to `perf/full-parity`; if you want
   to propose code, push a branch `review/<sha-short>` to the review remote.

## Builder rules

* Commit and push to `review` after **each** change:
  `git push review perf/full-parity`.
* Then stop and hand off to the reviewer. Read the review log before the next
  task; fix every `REQUEST CHANGES` / `BLOCK` in a new commit (no force-push,
  no history rewrite) and wait for re-review.
* Never push to `upstream`.
