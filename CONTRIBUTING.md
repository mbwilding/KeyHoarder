# Building KeyHoarder

Use the repository root. The Rust workspace contains the firmware, protocol, settings model, Configurator and tooling. Start with the [architecture](docs/architecture.md), [device guides](docs/devices/README.md) or [add a keyboard](docs/keyboards.md#add-a-keyboard). A real keyboard is optional for development.

## Tools

`nix develop` provides the pinned compiler, targets, Rust sources, Python, QEMU and Linux graphics libraries. With rustup, use Rust 1.100.1, the compiler pinned in the [release workflow](.github/workflows/release.yml). Install Python 3.11 or newer for packaging.

```sh
rustup toolchain install 1.100.1 --component rust-src,rustfmt,clippy
rustup override set 1.100.1
rustup target add wasm32-unknown-unknown thumbv7em-none-eabihf thumbv6m-none-eabi
cargo fetch --locked
```

Use a desktop with graphics support for the GUI. For live Linux access, see [udev rules](docs/linux.md).

## Commands

| Command | Result |
| --- | --- |
| `cargo desktop` | Run the native Configurator |
| `cargo web` or `cargo web serve` | Build WebAssembly and serve it on http://localhost:8000 |
| `cargo web serve 8080` | Use another port |
| `cargo web build` | Generate the site in `target/web` |
| `cargo xtask keyboards` | List registered keyboards and controllers |
| `cargo xtask firmware zsa/voyager` | Build the selected controller without flashing it |
| `cargo neuron` | Build the Defy controller target. Use `web-firmware` for the full distribution |
| `cargo xtask web-firmware` | Build the complete install catalogue under `target/web-firmware` |
| `cargo xtask screenshots` | Replace the generated PNGs in `docs/images` with the selected virtual Defy views |
| `cargo xtask links` | Check local Markdown links and headings |
| `cargo xtask all --list` | List [offline hardware replays](docs/harness.md) |

The `inspect-neuron`, `flash-neuron` and `check-recovery` aliases run specialist tools under `tools/neuron-inspect`. Some modes can change devices. For a normal installation use the [model guide](docs/quick-start.md#first-installation).

## Tests

```sh
cargo fmt --all --check
cargo test --locked --features neuron-inspect/flash,neuron-inspect/recovery
cargo test --locked -p configurator --all-targets
cargo test --locked -p dygma-neuron-wireless --features radio-trial
cargo test --locked -p defy-half --features dock-budget,mixed-budget
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p configurator --all-targets -- -D warnings
cargo clippy --locked -p configurator --lib --target wasm32-unknown-unknown -- -D warnings
python3 -m unittest discover -s packaging
cargo xtask links
```

Check shared code against different layouts. The standalone fixture lives outside the public catalogue.

```sh
for board in example/wired foostan/corne-mini zsa/voyager zsa/moonlander dygma/defy; do
  KEYBOARD="$board" cargo test --locked --lib -p keyboards -p keyboard-engine -p keyboard-settings -p keyboard-lighting -p usb-composite -p split-matrix -p hid-reports
done
```

For an attached keyboard running KeyHoarder, the following tests read settings without saving or flashing. The second needs two or more devices. Close other clients first.

```sh
ATTACHED="ZSA Voyager" cargo test --locked -p configurator an_attached -- --ignored
cargo test --locked -p configurator two_attached -- --ignored
```

Keep backups, flash dumps and private layouts outside Git. The normal builds need no vendor checkout. Optional QEMU suites require additional inputs described in the [harness](docs/harness.md).

## Reproduce a site build

```sh
cargo xtask web-firmware
export KEYHOARDER_WEB_FIRMWARE="$PWD/target/web-firmware"
cargo test --locked -p firmware-bundle -p firmware-installer -p firmware-manifest -p neuron-loader
cargo web build
(cd target/web/firmware && sha256sum --check ../../web-firmware/SHA256SUMS)
```

Without that variable, local web and desktop builds use the published firmware catalogue. To compare images, supply the previous annotated tag's manifest to `cargo xtask web-firmware previous.json` and a newer positive `GITHUB_RUN_NUMBER`. Local builds default to the workspace version.

## Browser regression test

With Google Chrome and Node installed, run the smoke test after the site build. It serves the local assets to an isolated page, disables WebGPU, exercises the editor, checks WebHID device filtering and simulates a failed download. No physical keyboard is opened.

```sh
npm install --prefix target/browser-tests --no-save --ignore-scripts playwright-core@1.60.0
NODE_PATH="$PWD/target/browser-tests/node_modules" node apps/configurator/tests/web.cjs
```

Set `CHROME_BIN` to the browser executable if Chrome is outside its usual installation directory. Keep `KEYHOARDER_WEB_FIRMWARE` set after building the packaged website to test the installer downloads and rejection of damaged images in Chrome.

## Releases

The [release workflow](.github/workflows/release.yml) runs on pull requests and pushes that touch the listed paths. Most Markdown edits are excluded. Only a successful run on `main` deploys the website and publishes downloads. The workflow can also be run manually from **Actions → Release → Run workflow**. Select `main` to publish.

Before publishing, check the [compatibility matrix and acceptance checklist](docs/verification.md). The website includes every supported firmware image. The first GitHub release includes all images and desktop archives. Later releases include changed firmware, desktop archives when their inputs change, the manifest and SHA256 checksums. A website change alone can deploy without creating a download release.

### Which firmware gets a new version?

Cargo supplies the major and minor version. The workflow run number supplies the patch version. Each annotated tag stores the complete deployed manifest. The builder first compiles each image with its previous version. If both the size and SHA256 match the previous manifest, that image keeps its version. Otherwise the builder compiles it with the new version.

For example, changing one Voyager key assignment can update only the Voyager firmware. A change to the shared keyboard engine can affect several models. The Defy halves share one scanner image, versioned independently of the Neuron.

### Desktop archives

The archives target Linux and Windows x86_64 and both Apple architectures. The macOS bundle has a local ad hoc signature. The archives have no publisher signature or notarisation.

The Windows MSVC target links the C runtime statically. Packaging uses LLVM's `llvm-readobj` to check that the executable can run without the Visual C++ Redistributable. Linux archives are built on Ubuntu 22.04 to keep the glibc requirement low. Avoid copying compiled dependencies from a newer distribution into that build.

## Documentation

Keep installation, updates and recovery together in `docs/devices/<vendor>/<model>.md`. Use the same vendor and model names as the keyboard manifest. Put detailed technical references in a sibling directory named after the model, as in the [Defy guide](docs/devices/dygma/defy.md#hardware-reference). Link each guide from the [device index](docs/devices/README.md) and run `cargo xtask links` after moving a page.

Run [Documentation screenshots](.github/workflows/screenshots.yml) manually to refresh committed screenshots. It captures the [selected scenes](apps/configurator/examples/screenshots.rs) with no hardware, checks links and commits only changed images to the selected branch. Keep every image referenced in a guide or the README.
