# Building KeyHoarder

Use the repository root. The Rust workspace contains the firmware, protocol, settings model, Configurator and tooling. Start with the [architecture](docs/architecture.md), [device guides](docs/devices/README.md) or [add a keyboard](docs/keyboards.md#add-a-keyboard). A real keyboard is optional for development.

## Tools

`nix develop` provides the pinned compiler, targets, Rust sources, native build tools, QEMU and Linux graphics libraries. With rustup, use Rust 1.100.1, the compiler pinned in the [release workflow](.github/workflows/release.yml).

```sh
rustup toolchain install 1.100.1 --component rust-src,rustfmt,clippy
rustup override set 1.100.1
rustup target add wasm32-unknown-unknown thumbv7em-none-eabihf thumbv6m-none-eabi
cargo fetch --locked
```

Use a desktop with graphics support for the GUI. For live Linux access, see [udev rules](docs/linux.md).

## Repository layout

| Directory | Contents |
| --- | --- |
| [apps](apps) | The Configurator and website builder |
| [installers](installers) | Firmware validation, installation, updates and recovery |
| [crates](crates) | Shared keyboard, configuration and firmware libraries |
| [crates/dygma](crates/dygma) | Dygma device definitions, protocols, connections and firmware loaders |
| [keyboards](keyboards) | Keyboard manifests, layouts and hardware profiles |
| [firmware](firmware) | [MCU support, boards, shields, peripheral drivers and build targets](docs/architecture.md#hardware-boundaries) |
| [fixtures](fixtures) | USB descriptors and command names used by the Defy adapter, plus keyboards for tests |
| [qemu](qemu) | Guest programs for controller tests in the emulator |
| [tools](tools) | Cargo tasks, packaging, release selection and hardware utilities |

Keep device tools in `tools/<brand>/<model>/`, alongside the matching paths under `keyboards/` and `docs/devices/`. The [Defy tools](tools/dygma/defy) contain scanner packaging, hardware simulations and Neuron utilities. The [Moonlander tools](tools/zsa/moonlander) check revision A images. The [firmware tools](tools/firmware) share stack checks and file hashing across devices. Register commands in [xtask](tools/xtask/src/main.rs) so developers can run them from the repository root.

## Commands

| Command | Result |
| --- | --- |
| `cargo desktop` | Run the native Configurator |
| `cargo build-desktop` | Build the optimised native Configurator for packaging |
| `cargo web` or `cargo web serve` | Build WebAssembly and serve it on http://localhost:8000 |
| `cargo web serve 8080` | Use another port |
| `cargo web build` | Generate the site in `target/web` |
| `cargo web preview DIR [port]` | Serve a previously built site on localhost |
| `cargo xtask keyboards` | List registered keyboards and controllers |
| `cargo xtask firmware zsa/voyager-classic` | Build the selected controller without flashing it |
| `cargo neuron` | Build the Wireless Defy controller target. Use `web-firmware` for the full distribution |
| `cargo xtask udev-rules` | Print the Linux device rules generated from the keyboard catalogue |
| `cargo xtask web-firmware` | Build the complete install catalogue under `target/web-firmware` |
| `cargo xtask package-desktop VERSION` | Package existing release binaries for the current platform in `target/desktop` |
| `cargo xtask release` | Verify the catalogue and stage all firmware files in `target/downloads` when a release is due |
| `cargo xtask firmware dygma/defy-wired` | Build the experimental [Wired Neuron UF2 and scanner BIN](docs/devices/dygma/defy.md#wired-neuron-installation-and-updates) without touching hardware |
| `cargo xtask screenshots` | Replace the generated PNGs in `docs/images` with the selected virtual Defy views |
| `cargo xtask links` | Check local Markdown links and headings |
| `cargo xtask all --list` | List [offline hardware replays](docs/harness.md) |
| `cargo xtask scanner-test` | Run the optional [Defy scanner and radio replays](docs/harness.md#defy-scanner) |

The `inspect-neuron`, `flash-neuron` and `check-recovery` aliases run the [Defy Neuron utilities](tools/dygma/defy/neuron-inspect). The `cargo xtask flash-moonlander` tool uses `dfu-util` to verify a full revision A backup and an application image. Its optional install mode writes to hardware. For a normal installation use the [model guide](docs/quick-start.md#first-installation).

## Tests

```sh
cargo fmt --all --check
for board in example/corne-42 example/wired; do
  KEYBOARD="$board" cargo check --locked -p configurator
  KEYBOARD="$board" cargo check --locked -p configurator --lib --target wasm32-unknown-unknown
done
cargo test --locked --features neuron-inspect/flash,neuron-inspect/recovery
cargo test --locked -p configurator --all-targets
cargo test --locked -p dygma-neuron-wireless --features radio-trial
cargo test --locked -p defy-half --features dock-budget,mixed-budget
cargo clippy --locked --all-targets -- -D warnings
cargo clippy --locked -p configurator --all-targets -- -D warnings
cargo clippy --locked -p configurator --lib --target wasm32-unknown-unknown -- -D warnings
cargo test --locked -p xtask
cargo xtask links
```

Preview the nice!view screens on the host. The [renderer](firmware/shields/nice-view) uses the same pixels on the device.

```sh
cargo run --locked -q -p nice-view --example preview > target/nice-view.pbm
cargo run --locked -q -p nice-view --example preview -- light > target/nice-view-light.pbm
```

Check shared code against different layouts. The wired and six column Corne fixtures live outside the public catalogue.

```sh
KEYBOARD=dygma/defy-wired cargo test --locked -p dygma-neuron-wired -p defy-half --test wired --lib
KEYBOARD=foostan/corne-mini-36 cargo test --locked -p corne -p nice-nano-split -p split-radio -p keyboard-s140 -p usb-composite --features nice-nano-split/nice-view,usb-composite/layer-names
KEYBOARD=example/corne-42 cargo test --locked -p keyboards -p nice-nano-split
for features in device,nice-view device,left,nice-view; do
  KEYBOARD=example/corne-42 cargo build --locked --release --target thumbv7em-none-eabihf -p nice-nano-split --features "$features"
done
for board in example/wired foostan/corne-mini-36 zsa/voyager-classic zsa/moonlander dygma/defy-wireless; do
  KEYBOARD="$board" cargo test --locked --lib -p keyboards -p keyboard-engine -p keyboard-settings -p keyboard-lighting -p usb-composite -p split-matrix -p hid-reports
done
```

For an attached keyboard running KeyHoarder, the following tests read settings without saving or flashing. The second needs two or more devices. Close other clients first.

```sh
ATTACHED="ZSA Voyager Classic" cargo test --locked -p configurator an_attached -- --ignored
cargo test --locked -p configurator two_attached -- --ignored
```

Keep backups, flash dumps and private layouts outside Git. Normal builds need no vendor checkout. See the [offline firmware tests](docs/harness.md) for optional inputs. To check the Configurator's import and restore with your own Defy export, run `DYGMA_BACKUP=/path/to/backup.json cargo test --locked -p configurator private_bazecor_automatic_restore -- --ignored`. This test uses a virtual device.

## Build the Android app

Use the pinned Rust compiler, a JDK, Kotlin (`kotlinc`), Android SDK platform 36, Build Tools 36.0.0 and an Android NDK. The local build used NDK r28c. Set `ANDROID_HOME` to the SDK and `ANDROID_NDK_LATEST_HOME` to the NDK. Put the SDK platform tools, JDK and Kotlin compiler on your path.

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install --locked --git https://github.com/anomalyco/rune --rev 57c5d5a05d6c788f51a8f48553ec98b795e6a042 rune-cli
rune android build --manifest-path apps/android/Cargo.toml --abi arm64-v8a,x86_64 --target-dir target --out-dir target/android/keyhoarder-android --strip symbols
adb install -r target/android/keyhoarder-android/keyhoarder-android-universal.apk
```

This debug APK supports ARM64 phones and the x86_64 emulator. The [Android host](apps/android) handles device selection and permissions. The [shared editor](apps/configurator) uses the same configuration client as desktop. Test **Connect → USB** with a data cable, then pair the keyboard in Android settings and test **Connect → Bluetooth**. Firmware installation remains in the desktop and web apps.

To check the universal APK locally, also install the `armv7-linux-androideabi` and `i686-linux-android` Rust targets and run `apps/android/build.sh 0.1.0` from the repository root. Rune uses a debug key by default. Keep that APK for testing.

## Reproduce a site build

```sh
cargo xtask web-firmware
export KEYHOARDER_WEB_FIRMWARE="$PWD/target/web-firmware"
cargo test --locked -p firmware-bundle -p firmware-installer -p firmware-manifest -p dygma-neuron-loader
cargo web build
(cd target/web/firmware && sha256sum --check ../../web-firmware/SHA256SUMS)
```

Without that variable, local web and desktop builds use the published firmware catalogue. To compare images, supply the previous annotated tag's manifest to `cargo xtask web-firmware previous.json` and a newer positive `GITHUB_RUN_NUMBER`. Local builds default to the workspace version.

## Browser regression test

With Google Chrome and Node installed, run the smoke test after the site build. It serves the local assets to an isolated page, disables WebGPU, exercises the editor, checks WebHID device filtering, exercises Web Bluetooth with and without WebHID and simulates a failed download. No physical keyboard is opened.

```sh
npm install --prefix target/browser-tests --no-save --ignore-scripts playwright-core@1.60.0
NODE_PATH="$PWD/target/browser-tests/node_modules" node apps/configurator/tests/web.cjs
```

Set `CHROME_BIN` to the browser executable if Chrome is outside its usual installation directory. Keep `KEYHOARDER_WEB_FIRMWARE` set after building the packaged website to test the installer downloads and rejection of damaged images in Chrome.

## Releases

The [release workflow](.github/workflows/release.yml) runs on pull requests and pushes that touch the listed paths. Most Markdown edits are excluded. Only a successful run on `main` deploys the website and publishes downloads. The workflow can also be run manually from **Actions → Release → Run workflow**. Select `main` to publish.

Before publishing, check the [compatibility matrix and acceptance checklist](docs/verification.md). A change to a firmware image or the desktop or Android app inputs triggers a GitHub release. A website change alone can deploy without creating a release.

Every GitHub release includes all firmware downloads, including the experimental Defy Wired scanner BIN and Neuron UF2. The catalogue lists UF2 files separately so existing desktop clients can still read the BIN entries. The first release and releases with desktop or Android changes also include all three desktop apps and a signed Android APK. `SHA256SUMS` covers just these downloads. The website and annotated Git tag retain the full firmware manifest for installation and version comparisons. The build generates the checksums from the files it produces. The installer uses the catalogue to verify downloads.

On pushes, the workflow checks desktop and Android inputs against the last published release before starting the Linux, Windows and macOS jobs. Cancelling a run before deployment leaves the comparison unchanged. The next run includes changes since the last release, even across several commits. A firmware change alone can ship without waiting for a Mac runner. Pull requests and manual runs still build and verify all three desktop apps. Use a manual run on a branch to check changes to the packaging workflow without publishing.

The [release task](tools/xtask/src/release.rs) uses Cargo metadata, Git tags and the GitHub CLI to compare the complete catalogue with the last published downloads. Use a checkout with tags and an authenticated `gh` session. The task replaces `target/downloads`. Publishing is a separate workflow step.

### Which firmware gets a new version?

Cargo supplies the major and minor version. The workflow run number supplies the patch version. Each annotated tag stores the complete deployed manifest. The builder first compiles each image with its previous version. If both the size and SHA256 match the previous manifest, that image keeps its version. Otherwise the builder compiles it with the new version.

For example, changing one Voyager Classic key assignment can update only the Voyager Classic firmware. A change to the shared keyboard engine can affect several models. The Defy halves share one scanner image, versioned independently of the Neuron.

The website’s `firmware/manifest.json` records the desktop configurator version in `desktop`. The release task carries it forward from the last published release when the desktop build is skipped. The website and the desktop app use that version and the same filenames as the packaging task.

### Android package

The [release workflow](.github/workflows/release.yml) builds Android only on `main` when publishing desktop downloads. The APK and Play app bundle use the desktop version and the workflow run number as their Android version code. Run `apps/android/bundle.sh` after the universal APK build to generate and validate an unsigned bundle locally.

The Android job builds both unsigned packages on `main`. A separate signing job on the Linux self-hosted runner signs them, so the build code never runs next to the keystore. Only that job receives `ANDROID_KEYSTORE_BASE64` (a base64 encoded PKCS12 keystore with alias `keyhoarder`) and `ANDROID_KEYSTORE_PASSWORD` (the password for both the keystore and key). Both are organisation secrets shared with the repositories that publish Android builds. It checks both signing certificates before uploading the signed APK for GitHub Releases and the signed app bundle for Google Play. Keep a secure backup of both secrets outside the repository. Android requires the same signing key to install future updates over an existing release.

### Google Play

Upload the signed `android-play` workflow artefact to [Play Console](https://play.google.com/console/) for the first release of `com.keyhoarder.configurator`. Use the same app signing certificate as the GitHub APK. Complete the store listing, declarations and closed test setup, then submit the release for review.

After GitHub publishes a release, the Play job exchanges the workflow's OpenID Connect token for a short lived Google access token. The `GOOGLE_PLAY_PROVIDER` resource name and `GOOGLE_PLAY_SERVICE_ACCOUNT` email are organisation variables shared across repositories. The Google identity provider trusts the `wildingstudios` organisation on the `main` branch only, so grant the service account release permissions in Play Console only for the apps it should publish.

The [publisher](apps/android/publish.py) updates the live closed test (`alpha`) until production is live. After Google grants production access, set the variable `GOOGLE_PLAY_TRACK` to `production` to start production with the next app release, or promote the tested release in Play Console. Once production is live, the publisher selects it automatically.

If the same version is already awaiting submission, review or publication, the job reports its status and skips the upload. Complete any outstanding manual steps in Play Console. Resolve conflicting releases, rejections and unfinished rollouts before retrying. Changes to the publisher or its tests alone do not trigger new app downloads. Run `python3 -B -m unittest discover -s apps/android` to test track selection and upload checks offline.

### Desktop packages

Official desktop builds set `KEYHOARDER_DESKTOP_RELEASE=1` when compiling to enable app update notices by default. Source and package manager builds default to off. The user’s choice in **App settings** takes precedence. Set `GITHUB_RUN_NUMBER` when compiling a numbered release so the app version matches the download.

Run `cargo build-desktop` on Linux or Windows x86_64. On macOS use `cargo build-desktop --target aarch64-apple-darwin --target x86_64-apple-darwin`. Then run `cargo xtask package-desktop 0.1.0` with the desired version. The [packaging task](tools/xtask/src/desktop.rs) writes one download for the current platform to `target/desktop`. All three packages include the same [icon](apps/configurator/assets/icon.svg) and licences. They have no publisher signature or notarisation.

The [desktop build command](.cargo/config.toml) uses ThinLTO to optimise across crates in parallel and strips symbols from the executable. Firmware and WebAssembly keep the workspace release settings. The [web build](apps/configurator/xtask/src/main.rs) requests the WebAssembly library explicitly so native builds skip the extra shared library.

* **Linux** uses `curl`, `desktop-file-validate` and `mksquashfs`. The task checks the pinned [AppImage runtime](https://github.com/AppImage/type2-runtime/releases/tag/20251108) against its SHA256 before adding the application. CI builds on Ubuntu 22.04 for glibc 2.35 compatibility and extracts the AppImage to check the executable, launcher, icon and device rules.
* **Windows** links the MSVC runtime statically and embeds the icon and licence files in the executable. Packaging checks the imports and resources with LLVM's `llvm-readobj`.
* **macOS** uses `lipo` to combine and verify both architectures, `codesign` for an ad hoc signature and `hdiutil` for a compressed disk image. CI mounts the image and checks the app, icon and Applications shortcut.

## Documentation

Write shared instructions for any keyboard. Describe optional controls by capability. Keep vendor tools, reset buttons, supported revisions and backup formats in the device guides. Screenshots use a virtual Defy as the example.

Keep installation, updates and recovery together in `docs/devices/<vendor>/<model>.md`. Use the same vendor and model names as the keyboard manifest. Put detailed technical references in a sibling directory named after the model, as in the [Defy guide](docs/devices/dygma/defy.md#hardware-reference). Link each guide from the [device index](docs/devices/README.md) and run `cargo xtask links` after moving a page.

To refresh screenshots, open **Actions → [Documentation screenshots](.github/workflows/screenshots.yml) → Run workflow** and select a branch. The workflow runs only when started manually. It captures the desktop settings, overlay and other [selected scenes](apps/configurator/examples/screenshots.rs) without hardware, checks links and commits only changed images to the selected branch. To generate the images locally, run `cargo xtask screenshots`. Keep every image referenced in a guide or the README.
