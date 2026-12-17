# Working on the Defy firmware

Read [PLAN.md](PLAN.md) and the [2.6.0 evidence](docs/defy-2.6.0.md) before making changes. Keep the milestones and acceptance checks in the plan. Update its progress list and this handover at the end of each session. Record which checks ran, any new evidence, outstanding risks and the next concrete task.

## Handover

Port the **Defy Wireless Neuron** application to Rust with Embassy. Keep both stock keyboard halves working. The wired Neuron and half firmware ports come later.

The connected device reported package `v2.6.0`, Neuron `v2.2.1` and nRF52833. Use tag `Defy_v2.6.0` and its pinned libraries. The ignored checkout is on a newer revision with incompatible key data and storage layouts.

On 17 December 2026, formatting, 46 host tests, host and ARM Clippy, the ARM release build and the native Nix flake check passed via direnv. The application runs Embassy USB with read only Focus and HID. The [simulated host](firmware/neuron-wireless/tests/usb/main.rs) exercises the same USB code with synthetic half packets. Review the [descriptor differences and limits](docs/defy-2.6.0.md#embassy-usb-comparison). Physical SPIS input comes in stage 4.

**Start [stage 3](PLAN.md#3-establish-safe-startup-and-recovery)** offline. Extend `neuron-inspect` to validate ARM ELF load ranges against the reserved regions. Audit Embassy initialisation, UICR, VBUS, external crystal and interrupt ownership against the pinned sources before attempting a device trial. Revisit the HID version and extra association descriptor during compatibility testing.

Use `crates/defy-core/tests/replay.rs` and `firmware/neuron-wireless/tests/usb/typing.rs` as integration examples. Arm `Controller::response` before the transaction, process `transfer_each` after it, then call `Events::scan` for each matrix snapshot on the USB executor. Run `tick` and scan during idle periods so disconnects release keys. Supply the host state and both reset pin levels independently. Validate the assumed five byte key size and SPI timing when stock traffic becomes available.

No firmware dump or hardware trial has occurred. The storage boundary, startup handoff and recovery route remain unverified. Leave the connected keyboard operational. Get explicit permission before a disruptive device trial, bootloader entry or flash. Avoid the 1200 baud reset trigger. Never erase to read protected flash.

## Development

Use `nix develop` or direnv with `direnv allow` on a new checkout. Run from the repository root.

```sh
cargo fmt --all --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p neuron-wireless --features device --target thumbv7em-none-eabihf -- -D warnings
cargo neuron
nix flake check
```

`cargo neuron` only builds. Keep host tests as the default. Keep linker arguments local to each firmware target. Run the [offline comparison](docs/defy-2.6.0.md#repeat-the-release-check) when changing image handling.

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
