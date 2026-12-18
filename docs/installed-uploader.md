# Packaged Defy Wireless uploader

On 17 December 2026, static inspection of the archived Bazecor 1.9.0 AppImage and the installed Nix Bazecor 1.13.0 package found the same erase logic. **Both default to an erase request without a length.** Treat the end address as unknown for [recovery planning](recovery.md). Neither application was launched for this check.

## What the bundles do

In each main window renderer, webpack module `97555` implements the [nRF52833 uploader](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/NRf52833-flasher.ts). Trace the module imports to distinguish this code from another occurrence of the same erase constant.

* `uploadDefyWireless` passes `erasePairings` as the fourth argument. Both context initialisers set it to `!0` (true). The older call site passes true directly.
* True requests `E00027000#` for the [2.6.0 image](defy-2.6.0.md). False supplies a second field of `0x4b000` bytes, calculated as `466944 - 0x27000`. Only this latter request specifies the exclusive end `0x72000`.
* The uploader proceeds from erase to the upload loop without testing the erase response byte. It reuses the response variable for subsequent commands. After the last write it sends `S#` without waiting for a reply. A final response byte other than 65 triggers a warning and the success callback can still run. There is no readback comparison here.

These defaults cannot establish the command sent in any past session, the bootloader's interpretation or which settings survive.

## Repeat the static check

Set `image` to the AppImage path. The commands stream package files through existing tools without starting Electron.

```sh
app=usr/lib/bazecor/resources/app
bundle=$app/.webpack/renderer/main_window/index.js
sha256sum "$image"
7z x -so "$image" "$app/package.json" | head -c 100
7z x -so "$image" "$bundle" | sha256sum
7z x -so "$image" "$bundle" | rg -bo '.{0,55}(\(97555\)|erasePairings|NRf52833"\),).{0,75}'
7z x -so "$image" "$bundle" | rg -o '97555:function.{0,3100}'
```

| Linux x64 package | AppImage SHA256 | Renderer SHA256 |
| --- | --- | --- |
| 1.9.0 | `3d2cdc522ac7a1426d351487c3fe777fe7862bb22053526745c2ee02b31927ec` | `5624a84a1728d0ba3ea2bb354f1778ff248b2dc285bb724bcb3fcc780a0752c2` |
| 1.13.0 | `22e6abe94bfa81f421e26ff0b5826cccfee598fdd92572e6f8b8022498ece62f` | `f74eb57f7a4d021765121b93b505d84b4aca382dd52a0d4cc29ad491e7d15154` |

For the installed version, `nix-store -qR "$(dirname "$(dirname "$(readlink -f "$(command -v bazecor)")")")"` identified the active extracted package. Its renderer hash matched the 1.13.0 AppImage. These hashes identify local files and provide no independent verification of origin.

## Source and local observations

The sparse checkouts under `official/` are ignored. Compare [Bazecor 1.9.0](https://github.com/Dygmalab/Bazecor/tree/e6b51b607f25627492fb30d2a64c68c8eca6d27f) with [1.13.0](https://github.com/Dygmalab/Bazecor/tree/9ec3931d1bb28e31dc90676f351f2d5bcf2933af) using `git -C official/Bazecor show v1.13.0:src/renderer/controller/FlashingProcedure/input.ts` and the equivalent tag for the earlier version. Inspect the uploader and `src/api/flash/serialConnection.ts` alongside the context.

The connected unit still exposed application USB `35ef:0012`. The available Bazecor logs contained help and interface text but no recorded Neuron erase exchange. No SWD probe appeared in the USB inventory. No port was opened, update started or mode changed for these checks.

## Dygmalab GitHub flasher

Checked the [published releases](https://github.com/Dygmalab/firmware-flasher/releases) and the only advertised branch, main at `4966327`, on 18 December 2026. **Never run these tools to identify a device.** Even a missing image can fail too late. The entry point can request a mode change before the uploader reads the file.

| Source | Argument handling | Erase request if reached |
| --- | --- | --- |
| [0.1.0](https://github.com/Dygmalab/firmware-flasher/blob/4fd384a01b3dc86cf78a7d11eabcacf9c34a9407/src/main.js#L9-L21) | Defaults to a firmware path. The erase flag starts true and stays true. | Unsized even with `false` |
| [0.1.1](https://github.com/Dygmalab/firmware-flasher/blob/e3c563a738997b7e0406b37c0138f931035734de/src/main.js#L9-L34) | Validates both arguments. The comparison with `false` is ORed with an initial true value. | Unsized for either accepted flag |
| [main](https://github.com/Dygmalab/firmware-flasher/blob/49663279932689d35e94dd66560ae9e68790c9e3/src/main.js#L31-L105) | Explicitly selects full erase only for `true`. | Unsized for `true`. Sized through exclusive `0x72000` for `false` |

The two tags share [the same uploader](https://github.com/Dygmalab/firmware-flasher/blob/e3c563a738997b7e0406b37c0138f931035734de/src/nRF-flasher.js#L188-L251), Git blob `589df2848dc0f07cf9ab2f235f4bade511a0cbe9`. The [main revision](https://github.com/Dygmalab/firmware-flasher/commit/49663279932689d35e94dd66560ae9e68790c9e3) changed the argument logic after the tags. No reviewed revision offers an inspection mode. Erase length and prior software entry effects are separate risks.

The Linux release assets contained the packaged entry point and strings for upgrade and full erase. Static strings cannot verify the compiled branch logic or prove a build corresponds to a tag. Neither binary was executed.

| Asset | SHA256 |
| --- | --- |
| [0.1.0 Linux](https://github.com/Dygmalab/firmware-flasher/releases/download/0.1.0/flasher_linux) | `dd93e3dc6aa0c83f85be0bc36864aef9a3a196269731f6dd89eff6e04c0dfb3c` |
| [0.1.1 Linux](https://github.com/Dygmalab/firmware-flasher/releases/download/0.1.1/flasher-linux) | `c9d18c9e03f4aa13284049423b7442ddc58b197b4dd30041db298602d4cf188c` |

## Factory tools

Dygma's [recovery guide](https://support.dygma.com/hc/en-us/articles/15268333842333-I-can-t-flash-the-firmware-of-my-Dygma-Defy-or-Dygma-Raise-2) links to a separate [factory tool folder](https://drive.google.com/drive/folders/1jKKvD80MdEgsYzSJYOF36JSmjgA6hxQ3). Both inspected Electron packages use the same Defy wireless uploader. It starts with an unsized erase, follows with upload and write operations and requests application start afterwards. The device table distinguishes application `35ef:0012`, bootloader `35ef:0013` and wireless test device `35ef:0005`. Do not treat the test ID as proof of recovery.

| Package | SHA256 |
| --- | --- |
| Linux FlasherTools 10.4.6 AppImage | `f392c29d2a0b1a782497978082823252c8ece3a5f5ad708e9d6ae3dbd0ac99c3` |
| Windows FlasherTools Setup 10.5.3 | `3b47766c1fde7b80391d32b527d9036b66c9a5452b45264f0254be29b0f0212c` |

Static extraction with the existing 7z tool reads `resources/app.asar` directly from the AppImage and inside `$PLUGINSDIR/app-64.7z` in the Windows installer. For both, the following extract hash was `57f8b2736013512f4cc7d08f703895fd43e379efeb3ccc01a4846b73d6ac0b02`. No installer or flasher was launched.

```sh
rg -ao 'const NRf52833=.{0,1500}?__WEBPACK_DEFAULT_EXPORT__=NRf52833' "$asar" | sha256sum
```

The information request appears in the Raise 2 path. Bazecor 1.13.0 also has an [information parser](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/serialConnection.ts#L17-L48). Its callers send `I#` for [Raise 2](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/raise2Flasher/Raise2-flasher.ts#L115) and [Sonsei](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/sonseiFlasher/Sonsei-flasher.ts#L155). The [Defy path](https://github.com/Dygmalab/Bazecor/blob/9ec3931d1bb28e31dc90676f351f2d5bcf2933af/src/api/flash/defyFlasher/NRf52833-flasher.ts#L89-L99) goes to erase. No evidence establishes a safe information request on this bootloader. A program start field would not identify the bootloader base.
