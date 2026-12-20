# Offline QEMU harness

All offline replays run through `cargo xtask` from the repository root inside `nix develop`. Every command builds offline with the locked dependencies, pins its `official/` and registry inputs by SHA256 and fails on any missing expected line. `qemu-system-arm` comes from `PATH` or `QEMU_SYSTEM_ARM`. The shell scripts these commands replace were removed in December 2026 after each reproduced the recorded pass lines and case counts (see the [refactor baseline](memory.md#refactor-baseline)). On 20 December 2026 the suites that existed only for Focus, CDC, Layer Lens report 5 or the stock settings image were deleted: `cargo xtask journal` with its journal and volume modes, `cargo xtask dma`, the connection template and the journal, markers, startup and timings RF replays. The alarm, rearm and RF replays now drive the configuration HID endpoints with `config-protocol` requests.

| Command | Former script | Guest |
| --- | --- | --- |
| `cargo xtask connection` | `tools/connection/run.sh` | [`qemu/connection-guest`](../qemu/connection-guest/src/main.rs) |
| `cargo xtask connection --replay plain [--trace-stack]` | `tools/connection/replay.sh` with `TRACE_STACK` | `replay-guests` `rf-replay` example, traced by [`rf-trace`](../tools/neuron-inspect/examples/rf-trace.rs) |
| `cargo xtask connection --samples` | `tools/connection/samples.sh` | firmware `rf-samples` example |
| `cargo xtask rearm [--registration [--spi-diagnostics]] [--trace-expiry] [--trace-stack]` | `tools/rearm/run.sh` | firmware `rearm` example with [`qemu/rearm/memory.x`](../qemu/rearm/memory.x) and [`rearm-count`](../tools/qemu-trace/src/bin/rearm-count.rs) |
| `cargo xtask trial [--historical] [--candidate] [--bounded-clocks] [--rc-trial] [--n2-reboot] [--spi-diagnostics] [--settings-diagnostics] [--first-save [--half-probe] --review-sha256 <hex>]` | `tools/trial/run.sh`, `loader.sh`, `historical.sh`, `bounded/{build,run,rc_cases}.sh` | [`qemu/trial-guest`](../qemu/trial-guest/src/bin/startup/main.rs) |
| `cargo xtask rc [--half-probe]` | `tools/trial/bounded/rc.sh` | `qemu/trial-guest` with `rc-replay` |
| `cargo xtask alarm [--first-save \| --entry legacy\|key]` | `tools/trial/alarm.sh` with `FIRST_SAVE`, `ENTRY` | firmware `rearm` example with [the alarm guest](../qemu/alarm/alarm.rs) and its [HID mock](../qemu/alarm/hid.rs) spliced in |
| `cargo xtask check-guests` | none | Clippy for the guest packages in every feature set |

## Parallel runs

`cargo xtask all` runs all 14 suite invocations as parallel jobs. It uses half the logical cores by default; set `--jobs <n>` to change that, or pass `--only <name>,...` to run a subset. `--list` prints the names and commands. Each job is the ordinary `cargo xtask` command with `XTASK_JOB` set. Its Thumb builds go to `target/xtask/jobs/<job>/build` and its scratch and output directories sit under the same job directory. Host builds share `target/` because their tests read inputs at run time. Guest timeouts are multiplied by `XTASK_TIMEOUT_SCALE`, four by default. Logs and `status.tsv` go to `target/xtask/jobs/`. Without `DYGMA_BACKUP` the trial suites are skipped.

One emulated Cortex-M core runs in one host thread, so a single guest cannot use more cores. The timing suites also need `-icount` for deterministic instruction counts. Parallel jobs leave those counts unchanged. The first run builds each job's Thumb tree, about 230 MB each; later runs are incremental.

**Private inputs.** `cargo xtask trial` reads `DYGMA_BACKUP` for the board's private USB replay. `cargo xtask alarm --first-save` builds a synthetic profile with the `settings-pin` example of `neuron-inspect` and writes its fixture to the alarm scratch directory. The trial `--first-save` rehearsal fills the occupied stock settings pages with a synthetic pattern, since any content must survive install and rollback. Candidates are archived under `target/trial-candidate/<digest>/` with a manifest, as before.

**Scratch builds.** The trial and alarm commands copy the workspace and the pinned registry copies of `embassy-nrf 0.11.0` and `nrf-pac 0.4.0` into `target/scratch/<name>/`. Patches to registry code are applied only after the pre image hashes match. Line number edits are used only behind those hashes. Patches to our own sources are anchored text replacements that fail if the anchor is missing.

**Example switches.** The replay examples live in the `qemu/replay-guests` package. Its features mirror the board features and their implications. The examples still read `DEFY_*` build variables through `option_env!`, set by the xtask exactly as the scripts did.

**Former known failure.** The plain, stack and expiry rearm modes used to stop at `retry.rs:325` on a late socket release during service. Since Layer Lens left the keyboard endpoint on 20 December 2026 that case passes and every later case runs.
