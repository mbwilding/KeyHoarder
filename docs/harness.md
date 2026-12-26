# Offline QEMU tests

Use these tests for Defy controller changes that affect startup, timing, storage or recovery. They run in an emulator without connecting to a keyboard. For ordinary development, start with the [host tests](../CONTRIBUTING.md#tests).

## Set up

1. Enter `nix develop` from the repository root and run `cargo fetch --locked` to populate the Cargo cache. Guest builds run offline.
2. Use `qemu-system-arm` from the shell or set `QEMU_SYSTEM_ARM` to the executable path.
3. Check the local inputs for the suites you need. The [harness](../tools/xtask/src/harness.rs) and [startup checks](../tools/xtask/src/trial.rs) define the required paths and SHA256 values for vendor images under the ignored `official/` directory. Keep vendor images and personal backups out of Git. A missing or mismatched input stops the affected test.

Only the three `trial` suites in the parallel runner need `DYGMA_BACKUP`. Set it to the path of a local Bazecor export to include those tests. Without it, the runner reports them as skipped. The [settings tests](settings-store.md#save-tests) use synthetic data.

## Choose a test

| Command | What it checks |
| --- | --- |
| `cargo xtask all --list` | List suites and their commands without running them |
| `cargo xtask connection` | [Radio connections and callbacks](../qemu/connection-guest/src/main.rs) |
| `cargo xtask connection --samples` | RF sample handling |
| `cargo xtask connection --replay plain --trace-stack` | RF replay and stack usage |
| `cargo xtask rearm` | Timing of SPI replies |
| `cargo xtask rearm --registration --spi-diagnostics` | Scanner registration and SPI diagnostics |
| `cargo xtask trial` | [Controller startup](../qemu/trial-guest/src/bin/startup/main.rs) and USB behaviour |
| `cargo xtask rc` | Startup with the internal oscillator |
| `cargo xtask alarm --first-save` | Interrupted settings writes and recovery |
| `cargo xtask trial --dock-recovery-check` | Dock firmware size, startup and rollback constraints |
| `cargo xtask check-guests` | Clippy for the guest packages and their feature combinations |

## Parallel runs

Run `cargo xtask all` for the full set or choose suites by name. For example, this runs the connection and save tests with up to two jobs.

```sh
cargo xtask all --jobs 2 --only connection,alarm-first-save
```

The default job count is half the logical cores. Each job has a separate Thumb build, scratch directory and output under `target/xtask/jobs/<job>/`. Check `target/xtask/jobs/status.tsv` and the per job logs for failures and skips. If the host is under load, increase `XTASK_TIMEOUT_SCALE` from its default of four.

The timing suites use deterministic instruction counts. Check bus timing, reconnects and power loss behaviour separately on suitable hardware. See the [compatibility matrix](verification.md) for outstanding checks.
