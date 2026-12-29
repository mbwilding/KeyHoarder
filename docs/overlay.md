# Desktop overlay

See the active layer and held keys without leaving the app you are using. By default, only the keys appear. Clicks pass through the overlay. Switching between visible layers is instant.

![Defy overlay showing the Base layer with Q, D and a thumb key held](images/overlay.png)

## Try it

1. Open the [desktop app](https://github.com/mbwilding/KeyHoarder/releases). Connect a keyboard running KeyHoarder or choose **Add virtual** on Home.
2. Open **Home → Settings → Overlay** and choose **Always**. Select **Preview for 3s** to check the layout without switching apps.
3. Switch to another app or choose **Hide to tray**. To leave the configurator in the foreground as well, enable **Show when KeyHoarder has focus**.

The browser editor can assign an Overlay key. Displaying the layout requires the desktop app to be running and connected.

## Choose when the layout appears

| Mode | Behaviour |
| --- | --- |
| **Off** (default) | Hide the overlay for every keyboard. |
| **Always** | Show the active layer of the most recently used keyboard. |
| **Other layers** | Show temporary layers. Enable **Include toggled layers** to also show layers activated with **Move To** or **Toggle**. The default layer stays hidden. If several keyboards qualify, the most recently used one wins. |
| **On key** | Tap an Overlay key to toggle the layout. Hold it for a quick look and release to return to the previous state. |

### Keep a gaming layer hidden

Choose **Other layers** and leave **Include toggled layers** off (the default). Assign **Move To** or **Toggle** to enter your gaming layer. The overlay stays hidden on that layer. Hold **Shift To** for a temporary symbols layer and the overlay appears until you return to the gaming layer.

KeyHoarder checks the current layout on each keyboard, including unsaved changes. **Discard changes** restores the previous bindings. Layer names do not affect detection.

A layer can have both a permanent switch and a temporary hold. For example, the Moonlander can toggle its second layer or shift to it while a key is held. KeyHoarder checks the held keys as the layer changes. The firmware reports the layer number without the triggering action, so ambiguous combinations such as a macro and a one shot targeting the same locked layer can stay hidden. **Always** and **On key** bypass this filter.

### Assign an Overlay key

In the Layout Editor, select a key and choose **Media & LED → System → Overlay**. To keep a letter on tap, select **Hold** before assigning Overlay. Choose **Save changes**, then select **On key** in desktop settings.

Each keyboard keeps its own assignment and toggle state. For example, tap Overlay on a Defy, then hold Overlay on a Moonlander. The Moonlander layout takes over until you release the key. The Defy layout then returns.

**If the key does nothing**, try **Always** first. If that works, check the assignment on the active layer and the controller firmware. The published Defy Wireless Neuron firmware in release 0.1.57 can store the assignment but cannot send the Overlay event. The Neuron needs firmware with Overlay support. Updating the halves alone will not help. **Other layers** works without a dedicated key. Read the [update guide](quick-start.md#update-keyhoarder) before changing firmware.

## Timing

| Setting | Default | What it controls |
| --- | --- | --- |
| **Delay** | Instant | How long the trigger must remain active before the layout appears. |
| **Fade in** | Instant | How long the layout takes to reach its selected opacity. |
| **Fade out** | Instant | How long the layout takes to disappear after the trigger ends. |

**Delay** ranges from 0 to 5000 ms. **Fade in** and **Fade out** each range from 0 to 1000 ms. Hold **Shift** while dragging for finer control, or use the arrow keys for 1 ms adjustments. Move any slider fully left for **Instant** (0 ms). To skip brief layer changes, choose **Other layers** and set **Delay** to 300 ms. Returning to the default layer before 300 ms cancels the pending overlay. The key or layer determines how long the overlay stays visible.

**Preview for 3s** bypasses the delay. Choosing **Off** hides the layout immediately. Hover over a circled **i** for help, or select it to show the same explanation.

If you set a fade, it starts once the delay has elapsed and the first frame is ready. A fade shorter than a display refresh can finish in one frame.

### The overlay still fades on Instant

Some window managers and desktop environments add their own animations when the overlay opens or closes. On Wayland, the overlay’s layer namespace is `keyhoarder-overlay`. If your compositor supports layer rules, disable opening and closing animations for that namespace so KeyHoarder controls both fades.

On MangoWM, add this [layer rule](https://mangowm.github.io/docs/wm/window-management/rules/) to `~/.config/mango/config.conf` and reload the configuration.

```ini
layer_rule=layer_name:^keyhoarder-overlay$,no_animation:1
```

This leaves animations enabled for other layers.

## Appearance and displays

All keyboards share these settings on this computer. The screenshot shows **Other layers** with a custom background.

![Desktop settings with the display selector, background colour picker and timing sliders](images/app-settings.png)

| Setting | Default | Options |
| --- | --- | --- |
| **Display** | Follow Cursor | Follow the cursor between screens where supported. **Primary** uses the system’s main display. If none is reported, it uses the screen with the most pixels. |
| **Show when KeyHoarder has focus** | Off | Enable this to keep the overlay visible even when the configurator is the active window on another display. |
| **Position** | Bottom centre | Choose top or bottom, then left, centre or right. |
| **Width** | 20% | Choose 10% to 100% of the screen width. At 100%, the overlay spans the screen edge to edge. The keyboard keeps its proportions and fits within the screen height. |
| **Opacity** | 85% | Adjust the whole overlay from 10% to 100%. |
| **Background** | None | **None** shows just the keyboard. **Theme** and **Custom** add a panel with the layer number, layer name and keyboard name. **Theme** follows the app colours. **Custom** lets you pick a background colour. |

The overlay uses the selected display’s logical dimensions, so the desktop applies DPI scaling once. Moving from a landscape display to a portrait display keeps the same width proportion where space permits. On MangoWM, KeyHoarder reads the cursor’s monitor from the compositor while the overlay is visible. Other Wayland compositors choose the output when the overlay opens and may prevent it from following the cursor between screens.

## Use the system tray

Right click the tray icon and open **Overlay** to see the current mode and keyboard or the reason the overlay is hidden. Changing the mode here also changes Home settings. Select **Open KeyHoarder** to restore the window or **Quit KeyHoarder** to stop the app and overlay.

To run in the background at sign in, enable **Start at login** and **Start in tray** in [desktop settings](../apps/configurator/README.md#desktop-settings). For a single launch, use `--start-in-tray`.

**Screen privacy.** Anyone who can see your screen can see highlighted keys. Choose **Off** before typing sensitive information or sharing your screen.
