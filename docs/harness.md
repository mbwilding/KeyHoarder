# Offline firmware tests

Use QEMU for the Defy controller and [Unicorn](#defy-scanner) for the scanner and radio processors. Both run without a keyboard. Normal builds, packaging and the [host tests](../CONTRIBUTING.md#tests) need no external firmware or manufacturer source code.

## Set up

1. Enter `nix develop` from the repository root and run `cargo fetch --locked` to populate the Cargo cache. Guest builds run offline.
2. Use `qemu-system-arm` from the shell or set `QEMU_SYSTEM_ARM` to the executable path.
3. Run `cargo xtask all`. The `samples`, `replay-trace` and `alarm` suites work without external files. Set `DEFY_TEST_DATA` to include the other eleven.

## Optional inputs

Keep reference images and personal backups outside the repository. Set `DEFY_TEST_DATA` to an absolute directory path and put the files directly in that directory. A selected check stops if a required file is missing or fails verification. The [harness](../tools/xtask/src/harness.rs) and [startup checks](../tools/xtask/src/trial.rs) pin the expected versions.

| Check | Files |
| --- | --- |
| Controller and radio | `Wireless_neuron.hex` from Defy 2.6.0 and `rf_host_device.hex` |
| Historical startup | `Bootloader_v0.0.11_s140.hex`, `s140_nrf52_7.2.0_softdevice.hex` and optionally `n2_bootloader_1.0.0.hex` |
| Scanner and radio | `keyscanner.bin` from Defy 2.6.0, `ks_bootloader_1.0.0.uf2` and `rf_bootloader_1.0.0.hex` |
| Scanner recovery catalogue | The archived KeyHoarder wired reference `defy-bright-lab.bin` from `4e7f411` with SHA256 beginning `30d1996b` |

The USB typing replay and [settings tests](settings-store.md#save-tests) use generated layouts. No personal backup is needed.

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
| `cargo xtask check-guests` | Clippy for the guest packages and their feature combinations |

## Defy scanner

Run `cargo test --locked -p defy-half --features dock-budget,mixed-budget` for the simulated halves, Neuron and USB host. No archived images are needed. The [RF loss tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/loss.rs) check the lights and USB key reports when only one radio sees an outage. The [battery tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/backlog.rs) drop a percentage change and check that the scanner repeats it once without further requests from the Neuron.

Run `cargo test --locked -p defy-half --features dock-budget,mixed-budget --lib rf_idle_` for the [RF wake tests](../firmware/dygma/defy/rp2040/src/board/tests/usb/sleep.rs). These cover the default timers and a 60 ms interruption on one or both links that the Neuron misses. The first tap on either side must restore both sets of lights and reach USB exactly once, including the release.

The RF and [docked Bluetooth](../firmware/dygma/defy/neuron-wireless/tests/passkey/dock.rs) tests also set each timer to one minute, check the Neuron light during both idle stages and press a key after 130 seconds. Run the Bluetooth case with `cargo test --locked -p dygma-neuron-wireless --features radio-trial --test passkey docked_bluetooth_wakes`. These simulations check the LED levels and reports. Physical brightness and battery drain still need hardware checks.

The scanner tests change the input from 3,984 mV to 3,972 mV and back with the battery discharging. The voltage follows each sample, the percentage falls gradually and the estimate can rise again after charging starts. The Configurator tests check the voltage hints on Home, in the editor header and under **Settings → Battery**.

The RF battery tests also drop both copies of a percentage change before starting a Configurator subscription. The Neuron must obtain the new level without polling continuously.

`cargo xtask scanner-test` builds the optional Rust emulator and runs the Cortex M0 and M4 checks for radio startup, key scanning, lighting and wired communication. It writes the candidate images to `target/scratch/scanner-test/`. Keep the archived wired reference separate. The current scanner build produces a different image.

The [emulator](../tools/dygma/defy/src/bin/defy-replay) uses Unicorn and needs CMake, a C compiler, Clang and libclang. The Nix shell includes them. Other builds leave the emulator disabled. Run `cargo test --locked -p defy-tools --features emulator` to test the emulator helpers.

| Command | What it checks |
| --- | --- |
| `cargo xtask scanner-test --budget` | Flash and RAM limits, interrupted restores and recovery |
| `cargo xtask scanner-budget --monitor` | Paired scanners, link timing and recovery with the radio running |
| `cargo xtask trial --dock-recovery-check` | Generate the dock scanner and rehearse recovery with the [pinned Neuron image](../tools/dygma/defy/neuron-inspect/src/guarded.rs). The loader check rejects other controller builds |
| `cargo xtask scanner-test --cold-cable target/scratch/dock-recovery-check/clock-build` | Cold cable starts after the dock recovery check |
| `cargo xtask scanner-budget --dock-catalogue` | Check the dock image and recovery catalogue |
| `cargo xtask scanner-test --service-loader ZIP IMAGE...` | Replay the Defy 0.1.1 service loader archive against scanner images using `unzip` |

### Recovery tests

The [capture tests](../firmware/dygma/defy/neuron-wireless/tests/capture/recovery.rs) exercise updates, interruptions and rollback. The full suite needs `keyscanner.bin`, the local web catalogue and two sets of archived KeyHoarder scanners. In `DEFY_TEST_DATA`, use `defy-<variant>-old.bin` for revision `fc409f0` and `defy-<variant>-lab.bin` for `4e7f411`. The four variants are `keys`, `wired`, `strip` and `bright`. Keep these test images off physical keyboards.

```sh
cargo xtask web-firmware
cargo test --locked --release -p dygma-neuron-wireless --features paged-recovery --test capture -- --include-ignored
```

## Parallel runs

Run `cargo xtask all` for the full set or choose suites by name. For example, this runs the connection and save tests with up to two jobs.

```sh
cargo xtask all --jobs 2 --only connection,alarm-first-save
```

The default job count is half the logical cores. Each job has a separate Thumb build, scratch directory and output under `target/xtask/jobs/<job>/`. Check `target/xtask/jobs/status.tsv` and the per job logs for failures and skips. If the host is under load, increase `XTASK_TIMEOUT_SCALE` from its default of four.

The timing suites use deterministic instruction counts. Check bus timing, reconnects and power loss behaviour separately on suitable hardware. See the [compatibility matrix](verification.md) for outstanding checks.
