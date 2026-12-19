# Offline QEMU harness

All offline replays run through `cargo xtask` from the repository root inside `nix develop`. Every command builds offline with the locked dependencies, pins its `official/` and registry inputs by SHA256 and fails on any missing expected line. `qemu-system-arm` comes from `PATH` or `QEMU_SYSTEM_ARM`. The shell scripts these commands replace were removed in December 2026 after each reproduced the recorded pass lines and case counts (see the [refactor baseline](memory.md#refactor-baseline)).

| Command | Former script | Guest |
| --- | --- | --- |
| `cargo xtask connection [--template]` | `tools/connection/run.sh` with `TEMPLATE` | [`qemu/connection-guest`](../qemu/connection-guest/src/main.rs) |
| `cargo xtask connection --replay <plain\|journal\|markers\|startup\|timings> [--trace-stack [all]]` | `tools/connection/replay.sh` with `JOURNAL`, `MARKERS`, `STARTUP`, `TRACE_STACK` | firmware `rf-replay` example |
| `cargo xtask connection --samples` | `tools/connection/samples.sh` | firmware `rf-samples` example |
| `cargo xtask journal [--n2] [--volume [--stagger\|--compare] [--trace] [--stack]] [--parts] [--split] [--mode] [--later] [--cuts 1\|edit\|repeat] [--trace] [--trace-stack]` | `tools/rearm/journal.sh` with the same names in capitals | firmware `focus-replay` example |
| `cargo xtask rearm [--registration [--spi-diagnostics]] [--trace-expiry] [--trace-stack]` | `tools/rearm/run.sh` | firmware `rearm` example with [`qemu/rearm/memory.x`](../qemu/rearm/memory.x) and [`rearm-count`](../tools/qemu-trace/src/bin/rearm-count.rs) |
| `cargo xtask dma --polls 8\|64 --first-socket 1\|2` | `fixtures/defy-usb/dma.sh` | firmware `focus-replay` with [patched embassy-nrf](../tools/xtask/patches/embassy-nrf-usb/out.rs) |
| `cargo xtask trial [--historical] [--candidate] [--bounded-clocks] [--rc-trial] [--n2-reboot] [--spi-diagnostics] [--settings-diagnostics] [--first-save --review-sha256 <hex>]` | `tools/trial/run.sh`, `loader.sh`, `historical.sh`, `bounded/{build,run,rc_cases}.sh` | [`qemu/trial-guest`](../qemu/trial-guest/src/bin/startup/main.rs) |
| `cargo xtask rc` | `tools/trial/bounded/rc.sh` | `qemu/trial-guest` with `rc-replay` |
| `cargo xtask alarm [--first-save \| --entry legacy\|key]` | `tools/trial/alarm.sh` with `FIRST_SAVE`, `ENTRY` | firmware `rearm` example with [the alarm guest](../qemu/alarm/alarm.rs) spliced in |
| `cargo xtask check-guests` | none | Clippy for both guest packages in every feature set |

**Private inputs.** `cargo xtask trial` and `cargo xtask alarm --first-save` read `DYGMA_BACKUP`. The persistence rehearsal also needs `DEFY_SETTINGS_PIN`. Profile pages are written under `/dev/shm` and removed afterwards. Candidates are archived under `target/trial-candidate/<digest>/` with a manifest, as before.

**Scratch builds.** The trial, alarm and DMA commands copy the workspace and the pinned registry copies of `embassy-nrf 0.11.0` and `nrf-pac 0.4.0` into `target/scratch/<name>/`. Patches to registry code are applied only after the pre image hashes match. Line number edits are used only behind those hashes. Patches to our own sources are anchored text replacements that fail if the anchor is missing.

**Example switches.** The firmware examples still read `DEFY_*` build variables through `option_env!`. The xtask sets them exactly as the scripts did. They become guest features when the examples move into `qemu/` in Phase 6.

**Known failure.** The plain, stack and expiry rearm modes stop at `keyboards/dygma/defy/neuron-wireless/examples/rearm/retry.rs:325`, as they did before the conversion at `61efd15`. Bisect separately.
