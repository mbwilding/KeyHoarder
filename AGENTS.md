# Working on the Defy firmware

Read [PLAN.md](PLAN.md) and the [2.6.0 evidence](docs/defy-2.6.0.md) before making changes. Keep the milestones and acceptance checks in the plan. Update its progress list and this handover at the end of each session. Record which checks ran, any new evidence, outstanding risks and the next concrete task.

## Handover

Port the **Defy Wireless Neuron** application to Rust with Embassy. Keep both stock keyboard halves working. The wired Neuron and half firmware ports come later.

The connected device reported package `v2.6.0`, Neuron `v2.2.1` and nRF52833. Use tag `Defy_v2.6.0` and its pinned libraries. The ignored checkout is on a newer revision with incompatible key data and storage layouts.

On 18 December 2026, formatting, 109 host tests with the flash and recovery features, host and ARM Clippy, the ARM release build, offline image checks, four simulated uploads and Nix flake evaluation for all three systems passed. The [simulated host](firmware/neuron-wireless/tests/usb/main.rs) exercises Embassy USB with synthetic half packets. Review the [descriptor differences and limits](docs/defy-2.6.0.md#embassy-usb-comparison). Both SPIS peripherals are linked. No live transfers have been tested.

**Continue [stage 4](PLAN.md#4-run-the-wired-path-on-the-wireless-neuron) offline.** Read the [SPIS integration notes](docs/spis.md). The [released half trace](docs/stock-half.md) confirms mode 1, a 2 MHz request and five key bytes. Fresh presence polls tolerate stale headers in replay. The [simulated SPI stall after a Neuron reboot](docs/stock-half.md#reconnect-limits) is deferred for later investigation. Read the [reset sequence and timing replay](docs/spis-timing.md). The normal divider path suggests 130.6 µs per socket under the traced clock assumptions. All five paired and 44 [staggered QEMU scenarios](docs/spis-timing.md#staggered-arrivals-and-usb-contention) passed. The largest staggered wait was 5,600 guest instructions with eight immediately ready descriptor reads. Paused EP0, suspend and resume passed host tests. Synchronous nRF USB DMA waits have no verified upper bound. All 13 [USB interruption scenarios](docs/spis-timing.md#usb-reset-and-interrupted-control-transfers) passed on the simulated host. The [power loss replay](docs/spis-timing.md#usb-power-loss-with-both-sockets-active) reproduced stale input when EP0 hides an outage. Housekeeping now samples VBUS independently. All 12 sampled reconnect cases passed. The [CLOCK_POWER handler](docs/spis-timing.md#brief-outages-between-samples) now latches USBREMOVED and feeds SoftwareVbusDetect. Keep S140 disabled. The [USB startup replay](docs/spis-timing.md#usb-startup-and-regulator-readiness) covers both sockets, 32 ARM power combinations and rapid reconnect. StartupVbus preserves one missed removal after a failed regulator wait. The [READY and pullup replay](docs/spis-timing.md#missing-ready-and-pullup-power-loss) verifies a late READY and recovery after power loss during connection. A missing READY still blocks USB. Keep enable alive to preserve the paired erratum workaround. The [delayed interrupt replay](docs/spis-timing.md#repeated-outages-and-delayed-clock_power) reduced peak USB enables per poll from 65 to one. The image now spans seven application pages. The [session replay](docs/spis-timing.md#delayed-removal-across-bus-reset-and-configuration) caught stale writes before interrupt delivery and fresh writes lost afterwards. The [configuration replay](docs/spis-timing.md#repeated-configuration-and-interrupt-masking) passed 512 host requests and 12 QEMU cases. Masking only CLOCK_POWER lets both SPI handlers run earlier. Eight immediately ready configuration requests still delayed the second rearm by up to 23,283 guest instructions. QEMU uses IRQ 6 for the second socket. Next investigate yielding between completed EP0 requests to bound bursts while preserving active transfers. EP0 can still wait indefinitely. Treat instruction counts as diagnostics only. Never cancel the active transfer or overwrite its buffers. Both reset lines remain inputs.

**Return to [stage 3](PLAN.md#3-establish-safe-startup-and-recovery) before any hardware trial.** Read the [startup audit](docs/startup.md), [memory analysis](docs/memory.md) and [rollback checklist](docs/recovery.md). The RF host skips the application stack word. Keep `cortex-m-rt/set-sp` enabled and leave VTOR forwarding intact. The inspector rejected the old ELF and verified the corrected one. Combined packaging runs entirely in memory.

Keep the investigation USB only. No new hardware purchases. The [passive recovery checker](docs/recovery.md#passive-usb-checks) confirmed the running application and private backup. Available logs show no bootloader enumeration. Do not force a transition. First obtain [vendor evidence](docs/recovery.md#evidence-still-needed-from-dygma) for safe entry and exit without a write.

Establish the installed bootloader revision, address, accepted image start and page erase behaviour through matching manufacturing evidence or authorised read access. The sized erase could overwrite two FDS pages. Neither the pinned release nor Focus identifies the installed boundary. Verify PCB revision, startup state, clocks, watchdog and an independent recovery route on matching hardware. The user supplied a private Bazecor JSON for settings restoration. It matches the Neuron ID and has a separate copy outside Git. Keep it private. Restoration, RF pairing and Bluetooth bond preservation remain unverified.

Use `crates/defy-core/tests/replay.rs` and `firmware/neuron-wireless/tests/usb/typing.rs` as integration examples. Keep `Bridge::run` polling both sockets before decoding buffered slots. Use `Controller::finish_link` for the immediate reply and `dispatch_next` for one slot at a time. Preserve each matrix transition. Run `tick` and scan during idle periods so disconnects release keys. Supply the host state and both reset pin levels independently. Validate actual SPI timing and reset behaviour when stock traffic becomes available. The ignored release folder also contains the pinned keyscanner.bin. Keep it out of Git.

The [Rust flasher](docs/neuron-flash.md) defaults to a dry run. Keep it offline. Serial ACKs are inferred and only tested with a mock. Use `cargo inspect-neuron --layout` with private captured words from `0xFF8` and, if erased, `0x10001014`. No such measurements exist yet. Local ignored checkouts include `official/Bazecor` at v1.13.0 and `official/firmware-flasher` at `4966327`. See the [package audit](docs/installed-uploader.md). The N-2 overwrite fix supports the lower layout but cannot identify this unit.

No firmware dump or hardware trial has occurred. Leave the connected keyboard operational. Get explicit permission before a disruptive device trial, bootloader entry, settings restore or flash. Avoid 1200 baud and all upgrade commands. Stock software entry requests an EEPROM erase before USB detach and may rewrite the last flash page. Never erase to read protected flash.

## Development

Use `nix develop` or direnv with `direnv allow` on a new checkout. Run from the repository root.

```sh
cargo fmt --all --check
cargo test --locked --features neuron-inspect/flash,neuron-inspect/recovery
cargo clippy --locked --features neuron-inspect/flash,neuron-inspect/recovery --all-targets -- -D warnings
cargo clippy --locked -p neuron-wireless --features device --target thumbv7em-none-eabihf -- -D warnings
cargo neuron
cargo inspect-neuron --elf target/thumbv7em-none-eabihf/release/neuron-wireless
nix flake check
```

`cargo neuron` only builds. Keep host tests as the default. Keep linker arguments local to each firmware target. Run the [offline release and packaging checks](docs/memory.md#repeat-the-offline-check) when changing startup or image handling.

## Git workflow

Commit and push each small, coherent change as soon as the relevant checks pass. Do this throughout the session, including after updates to the plan and handover.

* Review the staged diff and include only files belonging to the change.
* Use a concise commit message describing the change. Push the current branch to `origin` at `https://github.com/mbwilding/dygma.git`.
* Verify that the remote branch matches the local commit. Resolve push failures without force pushing or discarding other work. Report any commits that remain local.

## Conventions

* Use Australian English and concise prose. Avoid em dashes and hyphens as sentence punctuation. Keep code comments minimal. Omit session links from pull requests.
* Use Rust for tools as well as firmware. Keep shared crates allocation free, hardware independent and `no_std`. Add dependencies only for current functionality. Keep `ihex` on the host.
* Treat `official/` as local reference material. Inspect pinned objects with `git show`. Leave the checkout intact. Keep vendor binaries, SDKs, device identifiers, private settings and dumps out of Git. Preserve upstream provenance and review licences before distributing derived code or images.
* Distinguish source evidence, synthetic tests, device observations and hardware trials. Do not claim binary identity from a version string or a successful build.
