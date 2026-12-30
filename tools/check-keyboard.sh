#!/usr/bin/env bash
set -eu
cd "$(dirname "$0")/.."
vendor=paperbark
id=$vendor/reef
virtual=$vendor/grid
mkdir "keyboards/$vendor"
cleanup() {
    rm -f "keyboards/$id/keyboard.toml" "keyboards/$virtual/keyboard.toml"
    rmdir "keyboards/$id" "keyboards/$virtual" "keyboards/$vendor" 2>/dev/null || true
}
trap cleanup EXIT
mkdir "keyboards/$id"
cargo keyboard new "$virtual" --rows 5 --columns 14
cargo keyboard check "$virtual"
cargo keyboard preview "$virtual"
sed -e 's/example/paperbark/g' -e 's/Example/Paperbark/g' \
    -e 's/corne-42/reef/g' -e 's/Corne/Reef/g' \
    -e '/^artifact =/d' \
    -e 's/vendor_id = 0$/vendor_id = 0x1209/' -e 's/product_id = 0$/product_id = 0x0009/' \
    fixtures/keyboards/example/corne-42/keyboard.toml > "keyboards/$id/keyboard.toml"
cargo keyboard check "$id"
cargo keyboard preview "$id"
KEYHOARDER_TEST_KEYBOARD="$id" cargo test --locked -p configurator --lib -- hid_settings_round_trip_for_every_keyboard toml_round_trips_all_layouts catalogue_extension
cargo test --locked -p xtask --bin xtask only_supported_devices_and_required_loaders_get_access
cargo xtask udev-rules | grep -F 'ATTRS{manufacturer}=="Paperbark"'
cargo xtask firmware "$id"
for side in left right; do
    test -s "${CARGO_TARGET_DIR:-target}/thumbv7em-none-eabihf/release/paperbark-reef-$side.uf2"
done
