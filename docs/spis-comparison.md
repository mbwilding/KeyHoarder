# SPI rearming on stock and Embassy

On 18 December 2026, QEMU ran the released Wireless Neuron 2.6.0 interrupt handlers and two Rust builds on the same Cortex M4 model. **Keep the thread executor for now.** Moving the entire bridge to an interrupt avoided waiting for foreground work, but added six instructions when idle and moved key processing into the interrupt as well.

## Results

Counts start at the first SPIS handler instruction and include the store to TASKS_RELEASE. Each paired row gives cumulative counts for socket 1 then socket 2 from a single simultaneous arrival. Both sockets are armed even in the individual tests.

| Transfer | Active sockets | Stock | Rust thread | Rust interrupt |
| --- | --- | ---: | ---: | ---: |
| Status poll | 1 | 310 | 641 | 647 |
| Status poll | 2 | 310 | 718 | 724 |
| Status poll | Both | 310 / 663 | 724 / 1,237 | 730 / 1,243 |
| One key slot | 1 | 413 | 820 | 826 |
| One key slot | 2 | 413 | 897 | 903 |
| One key slot | Both | 413 / 869 | 903 / 1,595 | 909 / 1,601 |
| Four key slots | 1 | 413 | 1,042 | 1,048 |
| Four key slots | 2 | 413 | 1,119 | 1,125 |
| Four key slots | Both | 413 / 869 | 1,125 / 2,039 | 1,131 / 2,045 |

Stock swaps the input buffer pointers at `0x3278C`. The [Rust link](../crates/defy-protocol/src/spi.rs) copies the received slots into a batch before releasing the DMA buffer. Three more slots cost 222 extra instructions per socket in Rust. [Bridge](../firmware/neuron-wireless/src/wired.rs) polls socket 1 first, so a lone socket 2 waits another 77 instructions. Both designs defer key decoding until after rearming.

Stock processes END, requests ACQUIRE, then handles ACQUIRED in a second interrupt. The table assumes immediate acquisition with the lower IRQ number winning ties. When both END handlers finish before either ACQUIRED interrupt, the first release moves to 593 for polls and 799 for either data size. The second stays at 663 and 869 respectively. These are two simulated event orders. Actual semaphore delays are unknown.

## Foreground work

The busy case leaves 512 NOPs plus four control instructions in the interrupted foreground path. The thread executor waits for this work. Stock and the P7 interrupt executor finish rearming before it resumes.

| Paired arrival | Stock busy | Thread busy | Interrupt busy | Foreground resumes with interrupt executor |
| --- | ---: | ---: | ---: | ---: |
| Status | 310 / 663 | 1,240 / 1,753 | 730 / 1,243 | 1,935 |
| One slot | 413 / 869 | 1,419 / 2,111 | 909 / 1,601 | 8,765 |
| Four slots | 413 / 869 | 1,641 / 2,555 | 1,131 / 2,045 | 28,442 |

With paired full transfers the interrupt executor saves 510 instructions to the second release under this load. It then spends another 26,397 instructions before returning to the foreground. P6 SPIS can interrupt P7, but the same executor must finish its current poll before servicing newly woken tasks. Higher priority USB interrupts can still run. Thread mode USB processing would wait. This experiment gives the interrupt task exclusive ownership of the bridge and events. Production shares those with USB and housekeeping through single context state.

The next experiment should isolate buffer exchange and reply preparation, then hand off bounded batches to thread mode. Test backpressure and staggered arrivals during dispatch before considering a scheduling change. A buffer swap also targets the measured size penalty.

## Reproduce offline

Run `bash tools/rearm/run.sh` from the repository root in the cached development shell with QEMU available. The [runner](../tools/rearm/run.sh) needs the pinned local HEX, cached Cargo dependencies and the ARM target. The recorded runs used Rust 1.100.1, QEMU 11.1.2, MPS2 AN386 and the release profile. All 39 cases repeated with identical counts.

* The [guest](../firmware/neuron-wireless/examples/rearm.rs) occupies a separate QEMU memory region above the Neuron flash. The runner verifies the HEX digest, converts it with objcopy and redirects only the two SPIS base addresses in a temporary binary at `0x3C05C` and `0x3C074`. It reconstructs the link, HAL and nrfx objects and runs the released buffer, mutex and listening routines. It skips board startup. No vendor code is committed.
* A private Cargo path override redirects SPIS, GPIO and RTC1 in nrf-pac under `target/rearm`. Both Rust builds use the [board adapter](../firmware/neuron-wireless/src/spis.rs), Embassy nRF driver, clock read and connected bridge with outbound traffic drained. One uses the raw thread poll with Embassy's SEV wake context. The other uses InterruptExecutor on EGU0_SWI0. They exclude the production USB and housekeeping futures. The thread count includes returning from the stimulus and entering the poll. It omits WFE.
* Before timing, both drivers expose READY with RX capacity 130. A poll clocks two FF bytes. Data follows a separate successful SEND_START grant. The same [frames](../firmware/neuron-wireless/examples/spis-replay/frames.rs) clock 34 or 130 bytes with alternating press and release slots. The guest writes directly to the armed RX pointers, sets DMA amounts and END, models automatic acquisition for Embassy and pends IRQ 4 and substitute IRQ 6 together for paired transfers. It checks END clear, RELEASE, RX capacity, TX length and READY or OK. Stock data must also reach the input buffer and set the callback flag.
* The [counter](../tools/rearm/count.rs) uses one guest instruction per translation block. It checks handler order, release count, the software interrupt and the guest success marker. Stock counts include both passes through `0x3C058` or `0x3C068` to the store at `0x3C020`, excluding the emulator glue outside the application. For Rust it identifies the release store at offset `0x28` immediately after clearing END at `0x104` on the same register base. The resume column counts to the first return to interrupted foreground code. For the thread build that happens before the executor poll.

These counts measure guest instruction paths. QEMU does not reproduce Nordic bus timing, exception cycle costs, EasyDMA arbitration, flash waits or the radio. The [earlier replay](spis-timing.md) uses different boundaries and mock transfers. Neither establishes a physical margin in microseconds.
