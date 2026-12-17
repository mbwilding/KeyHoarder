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
