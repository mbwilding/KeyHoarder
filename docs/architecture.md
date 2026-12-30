# Architecture

A keyboard manifest selects hardware for each image. The [profile registry](../crates/hardware-profiles) resolves the controller into an MCU, Rust target, firmware package, build features and loader. The firmware builder, installer and Configurator use this same selection.

## Hardware boundaries

| Component | Responsibility | Example |
| --- | --- | --- |
| [MCU](../firmware/mcu) | Peripheral access, clocks, interrupts and DMA | nRF52833 and nRF52840 share nRF52 startup and critical sections |
| [Board](../firmware/boards) | Physical pins, power, flash partitions and bootloader entry | nice!nano v2 maps the Pro Micro connector to the nRF52840 |
| [Shield](../firmware/shields) | Switch wiring and key positions used by physical controls | The Corne uses five or six columns per side |
| [Driver](../firmware/drivers) | External device and bus operations | MCP23018 input and IS31FL3731 lighting |
| [Target](../firmware/targets) | Entry point, peripheral ownership and tasks for one executable | The nice!nano split target runs either half |
| [Keyboard](../keyboards) | Identity, layout, keymap, capabilities and image selection | Corne Mini selects two nice!nano halves |

Keep portable logic in [shared crates](../crates). The [dependency check](../tools/xtask/src/release.rs) follows normal and build dependencies, including transitive ones. Shared crates cannot depend on vendor adapters or firmware. Boards can use MCU support and drivers. Targets compose the layers and can use proprietary adapters such as the [Dygma protocols](../crates/dygma). An integrated board can own its switch wiring directly.

The [lighting engine](../crates/keyboard-engine/src/delivery.rs) reports changes to colours, brightness, effects and indicators. A board with local LED drivers can render those values directly. The [Defy adapter](../crates/dygma/split-link/src/delivery.rs) queues updates, retries them and [encodes each half’s packets](../crates/dygma/split-link/src/half_lighting.rs).

The USB runtime handles confirmation and reply delivery. A board can supply a [maintenance policy](../crates/usb-composite/src/service.rs) to select supported operations and confirmation keys. The [Defy policy](../crates/dygma/split-link/src/maintenance.rs) accepts confirmation from the working half during recovery.

The platform handles [diagnostic requests](../crates/usb-composite/src/platform.rs). Unsupported requests return `Unsupported`. The [Neuron adapter](../firmware/targets/defy-wireless/src/neuron.rs) collects loader reports, SPI counters and settings page information. This keeps the existing HID identifiers and replies independent of the implementation. The hardware profile interprets exceptional battery readings before the Configurator displays them.

## From switch to host

The [event handler](../crates/usb-composite/src/lib.rs) compares each matrix sample with the previous one. A change wakes key subscribers. While the host is online, a changed matrix or a pending rescan also runs the keyboard engine. A timer can request a rescan even when the keys stay still, for example when a hold action becomes due.

```mermaid
flowchart TD
    Scan["Debounced switches"] --> Rows["Compare logical rows"]
    Tick["Timer"] -->|Rescan due| Engine["Resolve key actions"]
    Rows -->|Changed| Engine
    Engine --> Reports["Queue HID reports"]
    Reports --> Host["Host input"]
    Engine -->|Layer changed| Display["Update layer"]
    Display --> Lights["Render lighting"]
    Display -->|Layer event| Watch["Configurator"]
    Rows -->|Key event| Watch
    Power["Battery or link change"] -->|Telemetry| Watch
```

The host receives normal typing reports whether or not the Configurator is open. Subscriptions deliver a separate stream of configuration events.

| Responsibility | Shared component | Hardware supplies |
| --- | --- | --- |
| Layout and features | [keyboard-manifest](../crates/keyboard-manifest) and [keyboards](../crates/keyboards) | Matrix, switch positions, wiring, factory layers and capabilities |
| Input | [split-matrix](../crates/split-matrix) and [keyboard-links](../crates/keyboard-links) | Scan samples, connection transitions, radio or cable delivery |
| Behaviour | [keyboard-engine](../crates/keyboard-engine), [hid-reports](../crates/hid-reports) and [keyboard-lighting](../crates/keyboard-lighting) | Time, switches and LED outputs |
| Power | [Battery policy and filter](../crates/keyboard-links/src/battery.rs) | Sensor readings, status conversion, sample limits and refresh policy |
| Bluetooth | [keyboard-bluetooth](../crates/keyboard-bluetooth) and [keyboard-s140](../crates/keyboard-s140) | Slot selection and storage, S140 pairing, reconnects, HID and live configuration |
| Configuration | [config-protocol](../crates/config-protocol), [config-client](../crates/config-client) and [usb-composite](../crates/usb-composite) | HID reports and encrypted Bluetooth transport where available |
| Persistence | [keyboard-settings](../crates/keyboard-settings) and [settings-store](../crates/settings-store) | Flash layout, erase and write operations |

The [wired fixture](../fixtures/keyboards/example/wired/keyboard.toml) exercises a single matrix without radio, LEDs or battery. The [Corne Mini (36 keys)](../keyboards/foostan/corne-mini-36/keyboard.toml) uses one profile for virtual, USB and Bluetooth sessions.

The Corne and Defy use [Bluetooth LE Secure Connections with Just Works](https://www.bluetooth.com/wp-content/uploads/Files/Specification/HTML/Core_v6.3/out/en/host/security-manager-specification.html) for new hosts. Both require a 128 bit key before enabling typing and configuration. First pairing has no protection against an active intermediary. Saved hosts reconnect with their original keys and security levels, including hosts paired with a passkey on older firmware.

The key engine resolves BT1 through BT5 and their matching clear actions through the same gestures and chords as other keys. The old Bluetooth key code is BT1. Local scans keep layers available without a host. New sessions wait for release before sending held keys. The Defy sends the tap colours with the layer in command 21, using a single range or a packed map of 35 keys and one shared thumb and strip colour per half. For other effects command 26 carries the map separately. The scanner animates the breathing locally.

## Corne and optional displays

The [Corne shield](../firmware/shields/corne) maps the matrix and Bluetooth controls. The [nice!nano board](../firmware/boards/nice-nano-v2) supplies typed pins and battery sampling. The [split target](../firmware/targets/nice-nano-split) runs the scan loop and the [split radio](../crates/split-radio) carries four rows and battery readings. In USB mode the left nice!nano owns the radio. In Bluetooth mode S140 grants short radio timeslots to poll the right half between host events. After 60 ms without a valid reply the engine releases the right keys. The left stores layouts and Bluetooth peers in separate flash pages. Both controllers sample VDDH for battery telemetry. The [installer](../installers/src/uf2.rs) adds the same local pairing record to each half on first installation. Hosted updates leave that page alone.

A display is an optional peripheral on each half. The [nice!nano connector](../firmware/boards/nice-nano-v2/src/device.rs) keeps TWISPI1 and the [standard nice!view pins](https://nicekeyboards.com/docs/nice-view/pinout-schematic/) separate from the matrix. D1 is chip select, D2 is MOSI and D3 is the serial clock. Rust ownership prevents a pin being assigned twice.

When a display is enabled, the board drives P0.13 high and waits 50 ms for the external supply to settle before starting SPI. This follows the [nice!nano v2 power configuration](https://github.com/zmkfirmware/zmk/blob/main/app/boards/nicekeyboards/nice_nano/nice_nano_nrf52840_zmk_2_0_0.overlay).

The [screen renderer](../crates/keyboard-screens/src/render.rs) draws the same layout for the Configurator and firmware. The [nice!view shield](../firmware/shields/nice-view) maps portrait coordinates to the physical panel and sends changed rows. The left half reads `Events::status` for the selected host, connection, active layer number, configured name and battery readings. During an encrypted Bluetooth session it samples [S140 RSSI](https://docs.nordicsemi.com/r/bundle/s140_v6.1.1_api/page/group_b_l_e_g_a_p_f_u_n_c_t_i_o_n_s.html) every 250 ms. The header shows one to five bars, with five at −55 dBm or stronger. The right half measures its own supply and reads the [nRF52840 link quality indicator](https://docs.nordicsemi.com/r/bundle/ps_nrf52840/page/radio.html) on authenticated polls before reusing the receive buffer. The [signal meter](../firmware/targets/nice-nano-split/src/signal.rs) converts each hardware sample to IEEE 802.15.4 LQI with `min(raw × 4, 255)`. It displays the first reading immediately, then averages samples over 250 ms. The meter rounds the average to a percentage of 255, doubles that percentage and caps it at 100%. The bars use the same displayed value. A 60 ms gap clears the reading and the sample window. The display uses no extra radio traffic and consumes no Configurator events.

The [Sharp LS011B7DH03 driver](../firmware/drivers/src/ls011b7dh03.rs) sends changed lines and redraws the full screen at startup, after a transfer error or when the right half switches between USB and battery. The [display task](../firmware/targets/nice-nano-split/src/device/display.rs) uses SPI at 500 kHz with DMA and switches VCOM every 33 ms. A static image needs only two bytes per interval. See the [panel timing and serial protocol](https://www.sharpsde.com/fileadmin/products/Displays/Specs/LS011B7DH03_24Jan24_Spec_LD-2023X03.pdf) and the [nice!view inversion interval](https://github.com/zmkfirmware/zmk/blob/main/app/boards/shields/nice_view/nice_view.overlay). The task and framebuffer are omitted unless the build enables `nice-view`.

## Wired example · ZSA Voyager Classic

One STM32F303 in the left half runs the engine for both sides. The right half has an I²C expander. The [scanner](../firmware/boards/zsa-stm32f303/scan.rs) maps both sets of switches into one logical matrix and debounces it for 5 ms.

```mermaid
flowchart TD
    Left["Left switches"] -->|GPIO| Scan
    Right["Right switches"] --> Expander["MCP23018 expander"]
    Expander -->|I²C| Scan
    subgraph MCU["STM32F303"]
        Scan["Scan both halves"] --> Matrix["Map and debounce rows"]
        Matrix --> Engine["Keyboard engine"]
        Engine --> USB["USB HID interfaces"]
        USB -->|Live edits| Engine
        Engine --> Renderer["Lighting renderer"]
    end
    USB <-->|USB cable| Host["Computer"]
    Renderer -->|I²C| LEDs["Left and right RGB drivers"]
```

The [controller](../firmware/targets/zsa-wired/src/main.rs) runs the USB task, a 1 ms timer and the scan loop concurrently. The loop yields between scan steps and waits 500 µs after each pass. Each I²C transfer can block for up to 5 ms. If the right half stops responding, its keys are released through debounce and the firmware retries the expander every 100 ms.

## Dygma Defy

### Wired Neuron

The [Wired Neuron](../firmware/targets/defy-wired) and both halves use RP2040s. The halves share one scanner image. Each initiates SPI transfers over its own cable. The Neuron uses DMA to exchange packets and routes each side by its reported identity, so either socket works. It runs the same key engine, USB HID interfaces and settings format as the Voyager Classic.

```mermaid
flowchart LR
    L[Left scanner] <-->|SPI| N[Wired Neuron]
    R[Right scanner] <-->|SPI| N
    N <-->|USB HID| H[Computer]
```

### Wireless Neuron

Each half has an [RP2040 scanner](../firmware/targets/defy-scanner) and a radio coprocessor. The scanner reads switches, drives the LEDs and requests battery readings from the coprocessor. The nRF52833 in the [Wireless Neuron](../firmware/targets/defy-wireless) runs the keyboard engine and maintains the host connection.

The [Dygma adapters](../crates/dygma) use the `dygma-` package prefix. The [half loader](../crates/dygma/half-loader) updates the scanners and the [Neuron loader](../crates/dygma/neuron-loader) updates the controller. Both currently use Defy flash layouts. Check the loader protocol, memory map and image validation for each new model before enabling installation.

### USB host with wired or RF halves

Each half can use its own cable or radio link. Key rows and battery readings travel towards the Neuron. Lighting and control messages travel back to the halves.

```mermaid
flowchart TD
    L["Left RP2040"] <-->|SPI| LR["Left radio"]
    R["Right RP2040"] <-->|SPI| RR["Right radio"]
    L <-->|Cable| Sockets
    R <-->|Cable| Sockets
    LR <-->|RF| Gateway
    RR <-->|RF| Gateway
    subgraph Controller["Neuron"]
        Sockets["Two SPI sockets"] <--> Bridge["Select each half's active link"]
        Gateway["RF gateway"] <--> Bridge
        Bridge <--> Engine["Keyboard engine and configuration"]
    end
    Engine <-->|USB HID| Host["Computer"]
```

The [bridge](../firmware/targets/defy-wireless/src/bridge.rs) handles socket transfers alongside USB. A 1 ms timer services deadlines and connection state. The [RF task](../firmware/targets/defy-wireless/src/rf_session.rs) exchanges packets with the gateway on a timer. On each half the [scanner loop](../firmware/boards/defy-half/idle.rs) polls active transfers and can sleep until a timer, switch or radio signal wakes it.

### Bluetooth host with cables or the dock

The Neuron switches from its RF gateway to the S140 Bluetooth stack. With both halves cabled, the computer can keep powering the Neuron while typing and configuration move to a Bluetooth host. With the Neuron docked in the left half, the left scanner relays the right half’s traffic.

```mermaid
flowchart TD
    subgraph Cabled["Both halves cabled"]
        CL["Left scanner"] <-->|Cable| CN["Wireless Neuron"]
        CR["Right scanner"] <-->|Cable| CN
        PC["USB computer"] -->|Power only| CN
    end
    subgraph Docked["Neuron in the left half"]
        DR["Right scanner and radio"] <-->|RF| DL["Left radio and scanner"]
        DL <-->|Dock contacts| DN["Wireless Neuron"]
    end
    CN <-->|Bluetooth HID| Host["Selected Bluetooth host"]
    DN <-->|Bluetooth HID| Host
```

These are alternative connections. In the [dock path](../firmware/boards/defy-half/dock.rs), the wireless link between halves uses their coprocessors, leaving the Neuron’s radio available for Bluetooth. See [Defy Bluetooth controls](devices/dygma/defy.md#bluetooth) for pairing and switching back to USB.

## Live changes

The app owns a separate queue and state for each connected keyboard. It reads a checked snapshot and subscribes to changes. The same editor runs on desktop and WebAssembly. USB and Bluetooth share model validation and application of edits, with transport specific framing and restrictions. RF carries data between halves and the controller. A USB host still edits through HID while a half uses RF.

The system mixes events with timed work. Embassy tasks respond to transfers and signals. Layer, key and battery changes can reach the host without repeatedly requesting the whole state. Scanning a switch matrix, clocking SPI, maintaining a radio link, sampling batteries and waiting on host HID reads still involve timers or polling. No comparative latency, battery accuracy or energy measurements are implied.

See the [wire protocol](config-protocol.md), [settings records](settings-store.md) and [device guides](devices/README.md).

## Firmware and installers

The [installer workflow](../installers/src/workflow.rs) lists methods, components and progress steps for each supported board. Its [guide](../installers/src/workflow/guide.rs) supplies the instructions and actions for each stage. The Configurator translates them, handles file and device selection, stores recovery checkpoints and displays progress. The installer validates files, pairs images, checks the device and executes each operation. [Live updates](../installers/src/update.rs) compare component versions and require physical confirmation before entering the loader.

A component represents one physical part and references an image by its artifact name. The [catalogue](../crates/keyboards/src/lib.rs) lists all components and yields each distinct image once. The [status model](../installers/src/components.rs) compares installed versions by component with available versions by image. Parts sharing an image can have different installed versions. The driver owns the installation order and decides when to recheck the device.

| Hardware | Components | Release images |
| --- | --- | --- |
| STM32F303 | Controller | One application |
| nice!nano pair | Left and right controllers | Two UF2 files |
| Defy Wireless or Wired | Controller and two scanners | One controller image and one shared scanner image |

[Controller profiles](../crates/hardware-profiles/src/catalogue.rs) select the build, installer and USB access required by the hardware. The [builder](../tools/xtask/src/firmware.rs) enumerates the images and [dispatches each build](../tools/xtask/src/build.rs). [Dygma tooling](../tools/xtask/src/dygma.rs) handles scanner compilation, specialised linking and sealing. [firmware-manifest](../crates/firmware-manifest) stores and verifies the version, length and SHA256 of each image. [firmware-bundle](../crates/firmware-bundle) loads hosted or local packages and delegates validation to the selected [install driver](../installers).

Drivers declare backup import formats independently of update support. Every keyboard uses the native TOML backup format. The wireless Defy installer also recognises Bazecor JSON. Recovery checks the original firmware package, device identity and settings before restoring a checkpoint.

* **Corne** uses the [paired UF2 workflow](../installers/src/paired.rs) to verify both files and prepare the pair.
* **Defy Wired** uses the [stock serial bridge](../installers/src/dygma/focus.rs) to check both scanners, program the ones that differ and request the Neuron bootloader. The user copies the UF2 to the RP2040 boot drive. [Recovery](devices/dygma/defy.md#wired-neuron) reverses that order.
* **Defy Wireless** uses the stock Focus serial protocol for migration, sealed half images and the N2 loader. Live editing has a separate HID protocol. A stock install updates the scanners first. An update from KeyHoarder updates the controller first.
* **STM32** uses DFU, checks the flash map and installed model, preserves settings during an update and verifies pages before restart.

The build and installer both validate the supported Neuron profile. A matching checksum alone cannot establish whether an image belongs on a particular keyboard. [Add a keyboard](keyboards.md#add-a-keyboard) documents the manifest fields and loader requirements.
