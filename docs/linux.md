# Linux keyboard access

Install the [KeyHoarder udev rules](../packaging/linux/70-keyhoarder.rules) once on a desktop using systemd and logind. The active local user gets access when a matching device appears, including after a Bluetooth reconnect or a change into loader mode. Keep the filename starting with `70` so the rules run before `73-seat-late.rules`.

## Install

On [NixOS](#nixos), use the module below. On other distributions with a writable `/etc/udev/rules.d`, open a terminal in your download folder.

**Desktop app.** Download the [Linux AppImage](https://github.com/mbwilding/KeyHoarder/releases) and extract the rules it contains. Replace `<version>` with the version in the filename.

```sh
app='./KeyHoarder-<version>-linux-x86_64.AppImage'
chmod +x "$app"
"$app" --appimage-extract packaging/linux/70-keyhoarder.rules
rules=squashfs-root/packaging/linux/70-keyhoarder.rules
```

**Browser only.** Download [70-keyhoarder.rules](../packaging/linux/70-keyhoarder.rules) and run `rules=70-keyhoarder.rules` in the terminal.

**For either option**, install the rules in the same terminal.

```sh
sudo install -Dm644 "$rules" /etc/udev/rules.d/70-keyhoarder.rules
sudo udevadm control --reload-rules
```

Reconnect the keyboard once. For Bluetooth, disconnect and reconnect the saved slot. Keep the pairing. Run `"$app"` in the same terminal as your usual desktop user, or open [KeyHoarder](https://keyhoarder.com/) in the browser. Browser device selection and permissions still apply.

## NixOS

Download [70-keyhoarder.rules](../packaging/linux/70-keyhoarder.rules) beside your NixOS module and include both files in the flake source. Use the following module, then rebuild and reconnect. If your host already includes the KeyHoarder feature, just rebuild. Open the downloaded AppImage with `appimage-run` or use the browser.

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

## Coverage

| Device | Access |
| --- | --- |
| Dygma USB | All products under `35ef`, including Defy Wired and Wireless, Raise 2, Sonsei and loaders. Also the original Raise on `1209:2200` and `1209:2201`. Covers USB, HID and serial. |
| Defy Bluetooth | Configuration with BlueZ reporting `0005:00000000:00000000` and `Dygma Defy 1` through `Dygma Defy 5`. Pair and connect before opening the Configurator. Firmware installation still requires USB. |
| ZSA | All USB, HID and serial devices under `3297`, plus STM32 DFU `0483:df11` and Teensy IDs `16c0:047x`, `048x`, `049x`, `04ax` and `04bx`. These shared loader IDs can also match other hardware. |
| Corne Mini | USB HID and serial on `1d50:615e` when the USB product name matches `Corne*Mini*` ignoring case. Other ZMK boards share this ID. KeyHoarder currently offers a virtual layout. |

Device permissions do not add firmware support. Raw HID access can expose keystrokes to applications running under your desktop account. Remove unused device rules if you want narrower access.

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
