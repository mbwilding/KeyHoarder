# Working on the Defy firmware

Read [PLAN.md](PLAN.md) and the [2.6.0 evidence](docs/defy-2.6.0.md) before making changes. Keep the milestones and acceptance checks in the plan. Update its progress list and this handover at the end of each session. Record which checks ran, any new evidence, outstanding risks and the next concrete task.

## Handover

Keep [post-parity improvements](IMPROVEMENTS.md) for a later session. The owner reports lighting lag on both press and release of a momentary layer key. Prefer nonblocking Embassy I/O and bounded work throughout the port.

Port the **Defy Wireless Neuron** application to Rust with Embassy. Keep both stock keyboard halves working. The wired Neuron and half firmware ports come later.

The connected device reported package `v2.6.0`, Neuron `v2.2.1` and nRF52833. Use tag `Defy_v2.6.0` and its pinned libraries. The ignored checkout is on a newer revision with incompatible key data and storage layouts.

On 18 December 2026, formatting, 255 host tests with the flash and recovery features, host and ARM Clippy, the ARM release build, offline image checks, four simulated uploads and Nix flake evaluation for all three systems passed. The [simulated host](firmware/neuron-wireless/tests/usb/main.rs) exercises Embassy USB with synthetic half packets. Review the [descriptor differences and limits](docs/defy-2.6.0.md#embassy-usb-comparison). Both SPIS peripherals are linked. No live transfers have been tested.

**[Stage 4](PLAN.md#4-run-the-wired-path-on-the-wireless-neuron) has passed offline checks only.** The [Focus candidate](docs/memory.md#focus-candidate) at `7ff05d5` occupies 65,088 load bytes across sixteen application pages in the default build. The [lifecycle tests](docs/spis.md#wired-lifecycle-and-wake) cover each hand first, both socket assignments, hotplug, rapid typing, host resume and permitted key wake. The [released half trace](docs/stock-half.md) confirms mode 1, a 2 MHz request and five key bytes. The [lost grant retry](docs/stock-half.md#lost-grant-recovery) prepares one BUSY after three initial polls. That threshold and the scripted retry need stock verification.

All five paired, 76 staggered and 12 configuration [ARM scenarios](docs/spis-timing.md#focus-input-processing) passed twice with identical counts. QEMU uses IRQ 6 for the second socket. The largest staggered wait was 5,521 guest instructions while scanning. These 93 scenarios exercise the standalone bridge. Treat counts as diagnostics. The traced 130.6 µs spacing is conditional. No measured hardware margin exists.

The [Focus inventory](docs/bazecor-focus.md#coverage-and-remaining-work) tracks 77 advertised commands out of 89. All 43 passive Bazecor settings and both private export tests passed, including 35 numeric readbacks across an emulated USB reset. Skip `wireless.rf.syncPairing` even when empty. Keep the version truthful and settings volatile until flash storage is verified. The [legacy client tests](docs/bazecor-focus.md#legacy-rust-client) passed all 13 cases. Run `cargo test --locked --manifest-path tools/legacy-focus/Cargo.toml` with the reference present. Keep client dependencies in that manifest under dev dependencies. Read the [storage layout](docs/focus-storage.md), [upgrade audit](docs/focus-upgrade.md) and [hardware and pairing audit](docs/focus-hardware.md) for the 18 investigated names. Help, a successful client return and a cached value are all insufficient evidence of hardware behaviour. Keep the eleven remaining updater names and pairing out of help. A rejected short binary write blocks further Focus input until session reset. Never route its bytes to text commands. The [178 Focus cases](docs/focus-timing.md#layer-lens-bursts) passed twice at `c4d32ba` with identical counts across 15,723 paired completions. Use the Rust trace analyser with QEMU. With Superkeys and combos enabled, socket two peaked at 4,523 guest instructions on the hold decision and 4,224 on combo resolution. Late macro uploads reached 6,988 with incoming keys and 8,714 with paired lighting reads. Use `focus-trace --profile 125 18` for the original delay. Compiler inlining differed between the replay and device builds. The host test checks both socket orders over 168 colour packets. Keep the controller borrow out of the scan, dispatch new slots on the next wake and retain the final socket poll before USB. Coincident deadlines and replacing active bindings remain untested.

Read the [wired delivery notes](docs/lighting-stock.md#asynchronous-wired-delivery). The 29 USB lighting tests and the pinned effect ID and LED map check passed offline. The Neuron targets stock 2.6.0 halves. Keep full palette lengths and Stalker offsets aligned with the released receiver. Both sockets handle asynchronous lighting, reconnect, retry and layer changes. Rendering and physical timing remain unverified. Settings are volatile. [Automatic Layer Lens](docs/lighting-hid.md#rust-usb-delivery) sends raw USB report 5 on layer and gesture events. Keep the separate bounded queue, release of outstanding holds and empty layer fallback. Bazecor still gates its Lens UI by version. [Partial edits and legacy aliases](docs/lighting-stock.md#partial-edits-and-legacy-aliases) follow the pinned 2.6.0 map. Keep incomplete groups atomic and legacy RGB writes separate from the wired palette. The [effect keys and Focus steps](docs/lighting-stock.md#effect-selection) share asymmetric wrap rules. Shift reverses physical actions only. Keep numeric parsing independent of text arguments. The [Lens burst tests](docs/lighting-hid.md#bursts-during-colour-transfers) preserve order within capacity and verify final releases after overflow. The socket two peak in Lens cases was 7,154 with USB first. The longest full turn reached 14,357 guest instructions during queue compaction after both rearms. Next profile staggered arrivals during compaction. LED toggle and handling while disabled remain open. Mixed reads and key frames with staggered arrivals still need replay. Preserve the distinction between physical index 123 and the editor bulk selection. Keep the layer latency work in the [later improvements list](IMPROVEMENTS.md).

[Physical recovery](docs/physical-recovery.md) is prepared only. The user selected passive observation. Do not enter the bootloader, open serial ports, run Bazecor against hardware or flash. The [guarded reboot](docs/n2-reboot.md) passed synthetic tests, ARM Clippy and layout inspection. It is disabled by default. A confirmed request in an enabled build can erase the last page. Keep it separate from Bazecor updates. Restore the ordinary build with `cargo neuron` after inspecting the optional image.

Keep S140 disabled. Only mask CLOCK_POWER around session power processing. Preserve the separate removal latches and cooperative USB retry. A missing READY, DMA completion, EP0 or remote wake event can block USB indefinitely. Never cancel an active transfer, enable or wake operation or overwrite DMA buffers. Keep both reset pins as inputs. Read the [watchdog audit](docs/startup.md#watchdog-and-clock-handoff) before changing clock or watchdog handling. The [physical acceptance record](docs/spis.md#hardware-acceptance-record) is open. The next step is stage 3 recovery evidence.

**Return to [stage 3](PLAN.md#3-establish-safe-startup-and-recovery) before any hardware trial.** Read the [startup audit](docs/startup.md), [memory analysis](docs/memory.md) and [rollback checklist](docs/recovery.md). The RF host skips the application stack word. Keep `cortex-m-rt/set-sp` enabled and leave VTOR forwarding intact. The inspector rejected the old ELF and verified the corrected one. Combined packaging runs entirely in memory.

Keep the investigation USB only. No new hardware purchases. The [passive recovery checker](docs/recovery.md#passive-usb-checks) confirmed the running application and private backup. Run `cargo check-recovery --identify` or the documented `--history` journal pipeline. All 38 retained application sightings matched the private export. None showed the bootloader. Both [GitHub release tags](docs/installed-uploader.md#dygmalab-github-flasher) select unsized erase even with `false`. Main still erases. Never use a flasher or another model’s information request for discovery. Do not force a transition. The [vendor enquiry draft](docs/recovery.md#vendor-enquiry-draft) has not been sent. First obtain [vendor evidence](docs/recovery.md#evidence-still-needed-from-dygma) for safe entry and exit without a write.

The [historical N2 audit](docs/n2-bootloader.md) found identical code at `0x77000` in two vendor images under ignored `official/boot-audit/releases`. Both passed `cargo inspect-neuron --bootloader <file.hex>`. Entry can write flash and unsized erase includes storage. The twelve zero USB serial supports port correlation only. The [expanded search](docs/n2-bootloader.md#search-for-the-lower-base) found no lower loader in 188 HEX inputs. The [application mode audit](docs/recovery.md#bootloader-identity-in-application-mode) matched all 89 cached Focus names and the device template. The USB serial identifies the chip. Neither EEPROM command reveals the base. Next seek vendor confirmation linking the private chip ID to a factory image and any subsequent loader changes. Keep the enquiry unsent unless authorised. Never substitute historical UICR words for installed measurements.

Establish the installed bootloader revision, address, accepted image start and page erase behaviour through matching manufacturing evidence or authorised read access. The sized erase could overwrite two FDS pages. Neither the pinned release nor Focus identifies the installed boundary. Verify PCB revision, startup state, clocks, watchdog and an independent recovery route on matching hardware. The user supplied a private Bazecor JSON for settings restoration. It matches the Neuron ID and has a separate copy outside Git. Keep it private. Restoration, RF pairing and Bluetooth bond preservation remain unverified.

Use `crates/defy-core/tests/replay.rs` and `firmware/neuron-wireless/tests/usb/typing.rs` as integration examples. Keep `Bridge::run` polling both sockets before decoding buffered slots. Use `Controller::finish_link` for the immediate reply and `dispatch_next` for one slot at a time. Preserve each matrix transition. Run `tick` and scan during idle periods so disconnects release keys. Supply the host state and both reset pin levels independently. Validate actual SPI timing and reset behaviour when stock traffic becomes available. The ignored release folder also contains the pinned keyscanner.bin. Keep it out of Git.

The [Rust flasher](docs/neuron-flash.md) defaults to a dry run. Keep it offline. The client now requires full historical ACK frames for erase, prepare, write and start. Mock tests cover fragmented replies and errors. Start delivery before handoff remains unverified. Use `cargo inspect-neuron --layout` with private captured words from `0xFF8` and, if erased, `0x10001014`. No such measurements exist yet. Local ignored checkouts include `official/Bazecor` at v1.13.0 and `official/firmware-flasher` at `4966327`. See the [package audit](docs/installed-uploader.md). The N-2 overwrite fix supports the lower layout but cannot identify this unit.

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
