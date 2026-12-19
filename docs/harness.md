# Offline QEMU harness

All offline replays run through `cargo xtask` from the repository root inside `nix develop`. Every command builds offline with the locked dependencies, pins its `official/` and registry inputs by SHA256 and fails on any missing expected line. `qemu-system-arm` comes from `PATH` or `QEMU_SYSTEM_ARM`. The shell scripts these commands replace were removed in December 2026 after each reproduced the recorded pass lines and case counts (see the [refactor baseline](memory.md#refactor-baseline)).

| Command | Former script | Guest |
| --- | --- | --- |
| `cargo xtask connection [--template]` | `tools/connection/run.sh` with `TEMPLATE` | [`qemu/connection-guest`](../qemu/connection-guest/src/main.rs) |
| `cargo xtask connection --replay <plain\|journal\|markers\|startup\|timings> [--trace-stack [all]]` | `tools/connection/replay.sh` with `JOURNAL`, `MARKERS`, `STARTUP`, `TRACE_STACK` | `replay-guests` `rf-replay` example |
| `cargo xtask connection --samples` | `tools/connection/samples.sh` | firmware `rf-samples` example |
| `cargo xtask journal [--n2] [--volume [--stagger\|--compare] [--trace] [--stack]] [--parts] [--split] [--mode] [--later] [--cuts 1\|edit\|repeat] [--trace] [--trace-stack]` | `tools/rearm/journal.sh` with the same names in capitals | `replay-guests` `focus-replay` example |
| `cargo xtask rearm [--registration [--spi-diagnostics]] [--trace-expiry] [--trace-stack]` | `tools/rearm/run.sh` | firmware `rearm` example with [`qemu/rearm/memory.x`](../qemu/rearm/memory.x) and [`rearm-count`](../tools/qemu-trace/src/bin/rearm-count.rs) |
| `cargo xtask dma --polls 8\|64 --first-socket 1\|2` | `fixtures/defy-usb/dma.sh` | `replay-guests` `focus-replay` with [patched embassy-nrf](../tools/xtask/patches/embassy-nrf-usb/out.rs) |
| `cargo xtask trial [--historical] [--candidate] [--bounded-clocks] [--rc-trial] [--n2-reboot] [--spi-diagnostics] [--settings-diagnostics] [--first-save --review-sha256 <hex>]` | `tools/trial/run.sh`, `loader.sh`, `historical.sh`, `bounded/{build,run,rc_cases}.sh` | [`qemu/trial-guest`](../qemu/trial-guest/src/bin/startup/main.rs) |
| `cargo xtask rc` | `tools/trial/bounded/rc.sh` | `qemu/trial-guest` with `rc-replay` |
| `cargo xtask alarm [--first-save \| --entry legacy\|key]` | `tools/trial/alarm.sh` with `FIRST_SAVE`, `ENTRY` | firmware `rearm` example with [the alarm guest](../qemu/alarm/alarm.rs) spliced in |
| `cargo xtask check-guests` | none | Clippy for the guest packages in every feature set |

## Parallel runs

`cargo xtask all` runs all 38 suite invocations as parallel jobs. It uses half the logical cores by default; set `--jobs <n>` to change that, or pass `--only <name>,...` to run a subset. `--list` prints the names and commands. Each job is the ordinary `cargo xtask` command with `XTASK_JOB` set. Its Thumb builds go to `target/xtask/jobs/<job>/build` and its scratch and output directories sit under the same job directory. Host builds share `target/` because their tests read inputs at run time. Guest timeouts are multiplied by `XTASK_TIMEOUT_SCALE`, four by default. Logs and `status.tsv` go to `target/xtask/jobs/`. Without `DYGMA_BACKUP` the trial suites are skipped. The plain rearm suite reports `known` while it stops at the recorded `retry.rs:325` failure.

One emulated Cortex-M core runs in one host thread, so a single guest cannot use more cores. The timing suites also need `-icount` for deterministic instruction counts. Parallel jobs leave those counts unchanged. On 20 December 2026, 16 jobs on 32 cores finished every suite in 293 seconds, reproducing all pass lines. The same suites take about 22 minutes of QEMU time one after another. The slowest job is the fully traced timing replay at 239 to 293 seconds, which bounds the total. The first run builds each job's Thumb tree, about 230 MB each; later runs are incremental.

**Private inputs.** `cargo xtask trial` and `cargo xtask alarm --first-save` read `DYGMA_BACKUP`. The persistence rehearsal also needs `DEFY_SETTINGS_PIN`. Profile pages are written under `/dev/shm` and removed afterwards. Candidates are archived under `target/trial-candidate/<digest>/` with a manifest, as before.

**Scratch builds.** The trial, alarm and DMA commands copy the workspace and the pinned registry copies of `embassy-nrf 0.11.0` and `nrf-pac 0.4.0` into `target/scratch/<name>/`. Patches to registry code are applied only after the pre image hashes match. Line number edits are used only behind those hashes. Patches to our own sources are anchored text replacements that fail if the anchor is missing.

**Example switches.** The replay examples live in the `qemu/replay-guests` package. Its features mirror the board features and their implications. The examples still read `DEFY_*` build variables through `option_env!`, set by the xtask exactly as the scripts did.

**Known failure.** The plain, stack and expiry rearm modes stop at `qemu/replay-guests/examples/rearm/retry.rs:325`, as they did before the conversion at `61efd15`. Bisect separately.
