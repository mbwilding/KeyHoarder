# Defy 2.6.0 reset and SPI timing

**Offline result.** The normal half transaction path leaves an estimated 130.6 µs or more between CS assertions under the clock assumptions below. The two halves have independent clocks and can finish together. A positive hardware margin remains unverified.

## Cold startup

Use [the v1.1 map and pinned sources](spis.md#reset-and-startup-order). These are absolute Thumb addresses in the pinned `Wireless_neuron.hex`.

| Stock path | Observation |
| --- | --- |
| `0x3E77A..0x3E79E` | Configure P0.28 then P0.29 as outputs. Clear the two output bits in that order. |
| `0x3E7E4` → `0x4BE2C` | After watchdog setup, initialise communications. Calls at `0x4BE9C` and `0x4BEA2` initialise SPIS1 then SPIS2. Both request READY before RF initialisation. |
| `0x3E7EC` → `0x4AFA8` | [Runtime setup](https://github.com/Dygmalab/Kaleidoscope-Dygma/blob/9b1fc45010916327337cd3275094ed904bab3cbd/src/kaleidoscope/Runtime.cpp#L29-L35) runs the setup hooks before device setup. Their execution contributes to the low interval. |
| `0x4AFB2` → `0x443C4` | Calls at `0x443C8` and `0x443CE` release P0.28 then P0.29 to inputs without pulls, before scanner setup and HID begin. |
| `0x441FA..0x4422C` | The separate explicit reset helper uses 10 ms low and a 50 ms wait after release. These are not cold startup timings. |

In Nordic SDK 17.1.0 `modules/nrfx/drivers/src/nrfx_spis.c` lines 332 to 342, 413 to 419 and 444 to 457, submitting buffers requests ACQUIRE. The ACQUIRED interrupt sets the pointers, triggers RELEASE and reports completion. The startup calls establish submission order. There is no explicit barrier proving both releases have finished before the halves leave reset.

### Rust reset policy

Keep P0.28 and P0.29 as inputs without pulls until the PCB, pulls, supply and reset routing are known. No reset pulse is implemented. High input readings alone cannot establish that either SPIS port is ready.

For a future authorised implementation, preload both output latches low before switching either pin to output. Keep both low while starting both ports. Release both to inputs without pulls in numbered order only after both have independently issued RELEASE with the expected READY buffers and idle CS. Never drive either line high. A failed or delayed second arm must not count as success. Define the failure and recovery path before enabling outputs.

In [Embassy nRF 0.11.0](https://docs.rs/embassy-nrf/0.11.0/src/embassy_nrf/spis.rs.html), `async_inner_from_ram` can yield while acquiring the semaphore. A first poll returning Pending does not establish readiness. In the [socket tests](../firmware/neuron-wireless/tests/usb/sockets.rs), either mock can stall there while the other has READY prepared. This tests the ordering assumption only.

The [Nordic semaphore](https://docs.nordicsemi.com/r/bundle/ps_nrf52833/page/spis.html) allows SPIS to acquire the buffers after TASKS_RELEASE. In the application built at `0bed547`, the shared driver clears END at `0x2EA16` and writes TASKS_RELEASE at `0x2EA1C`. For future instrumentation use an explicit indication after the store for each port. While both halves are held and CS is idle, cross check READY length 2, RX capacity 130, expected RAM pointers, END clear, END interrupt enabled and semaphore free. Neither ACQUIRED nor a free semaphore by itself proves this sequence. Keep active DMA buffers pinned and untouched.

## Minimum interval on the normal half path

Use [the pinned half image and file offset convention](stock-half.md#reproduce-the-trace). The short answer depends on a divider search inside each fresh bus acquisition.

1. Close at `31FC` sets CS high via `3210`, unlocks via `321E` → `3BC4` → `4578` and clears the open flag at `3224`.
2. A fresh open at `31B8` takes the unlocked path through `31D0` → `3BBC` → `44C0` → `44EE` → `B450`. It programs the divider before lowering CS via `31E2`. This path does not apply between a header and its body under one CS.
3. With 48 MHz peripheral clock, 2 MHz requested and prescale 2, `B4B8..B4C6` tests integer division of 48,000,000 by `2 × n` for n from 255 down to 11 inclusive. The quotient at 12 equals the request and continues. The quotient at 11 exceeds it and exits. That is 245 calls to `9488` and 244 loop backs.
4. Count seven caller instructions plus fourteen on the clean divider path `9488..94A2`, with three extra instructions at `B4B2..B4B6` for each continuation. This gives 5,877 instructions. With [RP2040 Table 82](https://datasheets.raspberrypi.com/rp2040/rp2040-datasheet.pdf#page=73), add two cycles per BL, one for the literal load, three for the three unconditional branches, one for BX and one per taken BLS. At zero wait states this is `244 × 32 + 28 = 7,836` cycles.
5. At 60 MHz this loop alone takes **130.6 µs**, or 8,358 whole cycles on the [64 MHz Neuron](https://www.nordicsemi.com/Products/nRF52833). Other work and stalls can lengthen this interval. Recheck for different clocks, binary versions, failed closes and alternative acquisition paths. There is no corresponding spacing guarantee across the two ports.

## Coincident completions

The [ARM replay](../firmware/neuron-wireless/examples/spis-replay.rs) runs the Rust bridge in QEMU with synthetic sockets and a configured USB event sink. Both requests complete on the same poll. Each marker counts **executed guest instructions**, including mock copies and marker overhead. Arm means entering the next mock exchange. Finish includes the buffered report work. The longest gap compares successive pending checks on the same mock within this poll. It omits the time after the last check until the executor returns.

| Input per half | First arm | Second arm | Finish | Longest gap | Checks per port |
| --- | ---: | ---: | ---: | ---: | ---: |
| Status poll | 411 | 834 | 1,194 | n/a | 1 |
| One key slot | 623 | 1,258 | 5,475 | 2,731 | 3 |
| Four alternating press and release slots | 947 | 1,906 | 16,962 | 3,052 | 8 |
| Four slots with 28 byte payloads | 947 | 1,906 | 9,864 | 2,115 | 8 |
| Four alternating full matrix and empty slots | 947 | 1,906 | 45,848 | 7,930 | 8 |

The original four key slot run at `fc69539` reached its second mock exchange after 28,807 instructions. With the same markers at `0bed547` it took 1,899. The table includes additional idle markers. [Bridge::run](../firmware/neuron-wireless/src/wired.rs) now polls both sockets before slot validation and between individual slots. It alternates hands when both have data and limits each turn to eight slots so USB can run. Preparation can still wait for ACQUIRED. The executor cannot interrupt a running USB poll to rearm SPI.

**Budget interpretation.** Against the conditional 8,358 cycle window, a hypothetical two cycles per instruction for the paired 1,906 instruction path would spend 3,812 cycles and leave 4,546 cycles (71.0 µs) for other costs. A completion just after a check may also wait for a slot to finish. At that same illustrative rate the 3,052 instruction gap alone costs 6,104 cycles. The dense matrix gap approaches the whole window even at one cycle per instruction. A later completion need not follow the same path as a simultaneous pair. These scenarios do not establish a worst case or prove a missed deadline.

The emulator omits real SPI registers, IRQ delivery, the USB driver, RTC reads, DMA contention, flash stalls and peripheral acceptance time. A hardware result needs, per socket, the next falling CS timestamp minus the time the new buffers become available. Record minimum slack over both sockets with staggered and coincident traffic under USB load. Account for setup time and measurement uncertainty. Check external CS counts against successful transfers because an ignored CS can return DEF without an END notification. No such observations exist yet.

## Repeat the instruction count

Use the project Rust shell with LLVM objcopy and QEMU available. This run used LLVM 21.1.8 and QEMU 11.1.2. No production dependency was added. The example uses the firmware link layout, so copy its vector table to the emulator's reset address. Only run this example in the emulator. It requests a system reset on termination. The success marker distinguishes completion from panic.

```sh
set -e
cargo build --locked --release --target thumbv7em-none-eabihf \
  -p neuron-wireless --features device --example spis-replay
elf=target/thumbv7em-none-eabihf/release/examples/spis-replay
mkdir -p target/half
llvm-objcopy -O binary --only-section=.vector_table "$elf" target/half/vectors.bin
timeout 8s qemu-system-arm -machine mps2-an386 -kernel "$elf" \
  -nographic -monitor none -serial none -nic none -no-reboot \
  -device loader,file=target/half/vectors.bin,addr=0,force-raw=on \
  -accel tcg,one-insn-per-tb=on -d exec,nochain -D target/half/arm.log
awk '
/^Trace / {
  i++
  if ($NF == last) next
  last = $NF
  if ($NF ~ /spis_replay5begin$/) {start=i; arms=checks=gap=0}
  if (start && $NF ~ /spis_replay5armed$/) arm[++arms]=i-start
  if (start && $NF ~ /spis_replay4idle$/) {
    p=checks%2
    if (checks>=2 && i-seen[p]>gap) gap=i-seen[p]
    seen[p]=i
    checks++
  }
  if (start && $NF ~ /spis_replay6finish$/) {
    if (arms!=2 || checks<2 || checks%2) exit 1
    print arm[1], arm[2], i-start, gap, checks/2
    start=0
    rows++
  }
  if ($NF ~ /spis_replay7success$/) ok=1
}
END {if (!ok || rows!=5) exit 1}' target/half/arm.log
```

The five output columns follow the numeric columns in the table. A gap of zero means there was no second check. The parser relies on unstripped marker symbols and one guest instruction per trace block. Recheck markers after compiler or QEMU changes.
