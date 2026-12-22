# Hosted firmware proposal

The [Pages workflow](../.github/workflows/pages.yml) currently builds the Configurator. The browser can open a local controller image and update a supported KeyHoarder Defy Neuron over WebHID and Web Serial. The [coordinated updater](neuron-flash.md#coordinated-defy-update) runs on Linux. Browser support for first installs and coordinated updates still needs implementation and hardware tests.

## Catalogue

Keep the build recipe, hardware revision, loader type and user instructions in each [keyboard manifest](keyboards.md). A model can have several components. A component can serve several targets, as with the Defy scanner image. An existing loader should need only manifest data for another compatible model. A different wire protocol needs a driver and tests. Keep erase limits, sequencing and identity checks in the driver.

Use a release job to build and test the selected firmware once. Have Pages copy the approved, versioned release files to `/firmware/<release>/<vendor>/<model>/` and generate `/firmware/index.json` from the manifests and actual artefacts. Include release and source revision, model, hardware revision, driver, initial install and update support, component, target, length and SHA256. Publish only complete sets. Keep the previous tested release for recovery. A new site deployment should not automatically offer an experimental build to every owner.

Add **Install firmware** to Keyboard Manager before connection. Stock firmware and bootloaders may have no KeyHoarder interface. Let the owner select a model and revision, then check the actual USB descriptors and memory map before enabling a write. Use the same catalogue for the connected keyboard’s Firmware page. Download and verify the entire selected set before restarting. Save backups locally. Require a new confirmation after any interruption. Verify readback and settings before reporting success.

## Drivers

| Hardware | First install and updates |
| --- | --- |
| Voyager STM32 | Use [WebUSB](https://developer.chrome.com/docs/capabilities/usb) for the DFU loader. Require `3297:0791`, the exact flash map and [application bounds](../README.md#zsa-voyager). Preserve the first 8 KiB and settings. Refuse the GD32 loader. |
| Moonlander Mark I revision A | Share the DFU transport. The ROM loader `0483:df11` is generic. Check the full backup for the matching application identity and [revision A layout](../tools/flash-moonlander.py) before writing. Check every byte after writing. Refuse revision B and unknown boards. |
| Defy Wireless Neuron with KeyHoarder | Use [WebHID](https://developer.chrome.com/docs/capabilities/hid) to back up and arm a single session. After one physical tap, use [Web Serial](https://developer.chrome.com/docs/capabilities/serial) for the right and left scanners, then the Neuron. Skip matching images. Stop on an unknown installed image or failed verification. The browser may need another device selection when USB changes identity. |
| Stock Defy | Treat first install separately. The [stock entry path](neuron-flash.md#software-bootloader-entry) can erase settings. Keep this unavailable until the stock backup, migration, scanner transition and a tested return to stock are supported. Never offer the standard development Neuron build as a release. |
| Corne Mini Choc | Offer left and right UF2 downloads from the same [ZMK build](https://github.com/mbwilding/zmk-config/blob/HEAD/build.yaml) with clear side labels. Check the nice!nano v2 and display variant. With the current ZMK layout, hold Enter and Delete, then press the inner home row key on the desired side. [Copy its UF2](https://zmk.dev/docs/user-setup) to the root of the mounted drive. Wait for it to restart and repeat on the other side. No browser USB write driver is needed. |

Check the browser’s available APIs and provide the tested external install instructions when unavailable. Include [ZSA’s platform setup](https://www.zsa.io/flash) where relevant. Test wrong revisions, stale or absent files, multiple matching loaders, rejected permissions, replugging, failed verification and recovery in simulation before any new live install.
