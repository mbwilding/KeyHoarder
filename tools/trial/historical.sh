history=official/boot-audit/releases/Bootloader_v0.0.11_s140.hex
sdk=official/NeuronWireless_defy/libraries/SDK/nRF5_SDK_17.1.0_ddde560/components/softdevice/s140/hex/s140_nrf52_7.2.0_softdevice.hex
echo "aa8117e2818ca8f5bbcf2972287621440eea54e2bb0dbf9443981a25c2cd76f5  $history" | sha256sum -c -
echo "c52b61a6ceeb58438dbef075abfc5f6812718dda78630b39e82a20829f09c125  $sdk" | sha256sum -c -
echo "b3f862a25e5033d17f2eb87f33e6c3fcadeb36c131296064d2cba41794828b7d  fixtures/defy-usb/bootloader-descriptors.bin" | sha256sum -c -
cargo inspect-neuron --bootloader "$history"
standalone=official/boot-audit/releases/n2_bootloader_1.0.0.hex
if [[ -f "$standalone" ]]; then
    echo "3eb6cf6880cd8160e866e967ed353df3675c10d886a69776e726f263d11198a2  $standalone" | sha256sum -c -
    cargo inspect-neuron --bootloader "$standalone"
fi
sed '/^:020000041000/,$d' "$history" >"$out/reference.hex"
echo :00000001FF >>"$out/reference.hex"
objcopy -I ihex -O binary "$out/reference.hex" "$out/reference.bin"
objcopy -I ihex -O binary "$sdk" "$out/sdk.bin"
cmp -n $((0x26634)) "$out/sdk.bin" "$out/reference.bin"
tail -c +9 "$out/sdk.bin" >"$out/vectors.bin"
tail -c +$((0x77000 + 1)) "$out/reference.bin" >"$out/n2.bin"
echo "a7deab65400df52c63804c6ce1b64ebf8c2da602fff8049ab2fbbe3342930496  $out/n2.bin" | sha256sum -c -
run_startup() {
    local scenario=$1 clocks=$2 trace=$3 guest=${4:-loader} image=${5:-application}
    timeout 10s qemu-system-arm -machine mps2-an386 -nographic -monitor none -serial none -nic none -no-reboot \
        -d in_asm,guest_errors,unimp -D "$trace" -kernel "$out/$guest.elf" \
        -device loader,file="$out/vectors.bin",addr=8,force-raw=on \
        -device loader,file="$out/n2.bin",addr=0x77000,force-raw=on \
        -device loader,file="$out/rf.bin",addr=0x27000,force-raw=on \
        -device loader,file="$out/$image.bin",addr=0x2e000,force-raw=on \
        -device loader,addr=0x20040000,data="$scenario",data-len=4 \
        -device loader,addr=0x20040004,data="$clocks",data-len=4 \
        -semihosting-config enable=on,target=native
}
