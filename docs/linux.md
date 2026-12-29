# Linux keyboard access

On a Linux desktop with systemd and logind, install the KeyHoarder udev rules once to give the active local user access to supported keyboards. Run the Configurator as your usual user. Only the setup commands need administrator access.

## Install

1. Open [KeyHoarder](https://keyhoarder.com/) in Chrome or Edge, or start the [desktop AppImage](#start-the-appimage).
2. Choose **Linux setup (udev)** on the welcome screen or in **App settings**. Select **Download rules** and keep the filename `70-keyhoarder.rules`. Both apps include the file, so this also works offline. A [direct download](https://keyhoarder.com/70-keyhoarder.rules) is available for the published web version.
3. On [NixOS](#nixos), use the module below. Otherwise open a terminal in the folder containing the file. Select **Copy commands** in the Configurator and run the following commands.

```sh
sudo install -Dm644 -t /etc/udev/rules.d 70-keyhoarder.rules &&
sudo udevadm control --reload && sudo udevadm trigger
```

The first command installs the rules. Keep the `70` prefix so they run before `73-seat-late.rules`. Reloading makes udev read the new file. [Triggering device events](https://man7.org/linux/man-pages/man8/udevadm.8.html) applies the rules to connected devices without a reboot.

Try connecting again. In the browser, choose **Connect USB** and grant access when prompted. If access is still blocked, reconnect the USB cable or disconnect and reconnect the saved Bluetooth slot. Keep the pairing. See [Verify access](#verify-access) if the problem persists.

## Start the AppImage

Replace `<version>` with the version in the downloaded filename.

```sh
app='./KeyHoarder-<version>-linux-x86_64.AppImage'
chmod +x "$app"
"$app"
```

To extract the rules without opening the app, run `"$app" --appimage-extract packaging/linux/70-keyhoarder.rules`, then run the [install commands](#install) from `squashfs-root/packaging/linux`.

## NixOS

Save `70-keyhoarder.rules` beside your NixOS module and include both files in the flake source. Add the following module and switch to the rebuilt configuration. Use `appimage-run` to start the AppImage or use the browser.

```nix
{ pkgs, ... }:
{
  hardware.bluetooth.enable = true;
  services.udev.packages = [
    (pkgs.writeTextFile {
      name = "keyhoarder-udev";
      destination = "/lib/udev/rules.d/70-keyhoarder.rules";
      text = builtins.readFile ./70-keyhoarder.rules;
    })
  ];
}
```

After the switch, run `sudo udevadm control --reload && sudo udevadm trigger` to apply the rules to connected devices.

## Coverage

The desktop and browser apps embed rules generated from the [keyboard definitions](../keyboards) at build time. The AppImage also contains a standalone copy. Reinstall the file when adding a newly supported model. Package maintainers can generate it with `cargo xtask udev-rules > 70-keyhoarder.rules`.

* USB and HID access matches the vendor and product IDs of keyboards with KeyHoarder firmware. Virtual layouts do not add permissions.
* The Defy installer also needs serial access. The Wireless Neuron uses its N2 loader. The Wired Neuron uses the normal mounted UF2 drive.
* ZSA installation uses the USB ID of each board’s DFU loader. Other devices can share the STM32 ROM DFU ID.
* Defy and Corne Bluetooth use the advertised name of each saved slot. For a local build, generate the rules from the same checkout with `cargo xtask udev-rules`. Pair and connect before opening KeyHoarder. Firmware installation still requires USB.

Raw HID access can expose keystrokes to applications running under your desktop account. Remove unused device rules if you want narrower access.

## Verify access

Run this in a terminal in the active desktop session. Look for the keyboard name and `read/write`. The device number can change on every connection.

```sh
for node in /dev/hidraw*; do
    [ -c "$node" ] || continue
    name=$(sed -n 's/^HID_NAME=//p' "/sys/class/hidraw/${node##*/}/device/uevent")
    access=restricted
    if [ -r "$node" ] && [ -w "$node" ]; then access=read/write; fi
    printf '%s  %s  %s\n' "$node" "$access" "$name"
done
```

If access is restricted, inspect the current node with `udevadm info /dev/hidrawN` and `getfacl /dev/hidrawN`. Check the name, HID ID and `uaccess` tag. Check the session with `loginctl session-status`. A manual ACL disappears on disconnect. If access works but discovery fails, check that the firmware exposes the configuration collection and close other keyboard apps.
