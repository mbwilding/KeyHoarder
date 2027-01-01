# Desktop overlay

Keep your active layer, typing speed or recent shortcuts in sight while using KeyHoarder or any other app. You can use any combination of the three views. Clicks pass through to the app underneath.

![Defy layer with held keys, a typing speed graph and three recent shortcuts](images/overlay-views.png)

## Try it

1. Open the [desktop app](https://github.com/wildingstudios/KeyHoarder/releases). Connect a keyboard running KeyHoarder or choose **Add virtual**.
2. Select **Overlay** before connecting or the stacked layers icon beside the cog in the keyboard editor. In narrow editor windows, choose **Overlay** from the keyboard selector. Select **Layer view** and choose **Always**. All views start off. Choosing a mode enables overlays.
3. If you have several monitors, choose the one to edit under **Layout for**. Drag a view to move it, drag a corner to resize it or use the arrow keys for fine adjustments.
4. Select **Preview for 3s** to see the selected view alongside your enabled views. The preview uses sample input and bypasses the delay. When it ends, your enabled views resume showing live activity.

The views use reports from connected KeyHoarder keyboards. The app does not install a system keyboard hook. The web editor can assign the Overlay action. Displaying the views requires the desktop app.

> **Screen privacy**
> **All keys** can reveal passwords. **Layer view** also highlights held keys. Hide overlays before typing sensitive information or sharing your screen. The app remembers your settings after a restart, including **All keys**. It keeps recent keystrokes and speed samples in memory and clears them when you switch off their view or disable overlays.

## Switch all views together

Use **Enable overlays** in the tray menu to hide every view and restore your last settings. While your views are hidden, **Enable overlays** also appears beside the preview button. Turning one view **Off** leaves the others alone. The tray also has **Hide keystrokes** to switch off just that view.

To use a keyboard key, open the Layout Editor, select a key and choose **Media & LED → System → Overlay**. Choose **Save changes**. If you want to keep a letter on tap, assign Overlay to **Hold**. A hold switches the views once. Releasing the key leaves them in that state.

The same switch works from any connected keyboard. Turning overlays back on with the key or tray menu skips **Delay** for views ready to show. Automatic layer changes still use your delay. **Keystrokes** starts with the next key you press. If no views are configured, the first press turns on **Layer view → Always**.

If the key does nothing, check the assignment on the active layer and the controller firmware. The Defy Wireless Neuron can store the assignment on 0.1.57 but needs 0.1.62 or later to send the Overlay event. The halves can stay on 0.1.57. See the [update guide](quick-start.md#update-keyhoarder). You can use all three views without assigning a key.

## Layer view

![Transparent Defy overlay showing the Base layer with Q, D and a thumb key held](images/overlay.png)

**Always** follows the most recently used keyboard. **Other layers** shows temporary layers and hides the default layer. Turn on **Include toggled layers** to include layers activated with **Move To** or **Toggle**. If several keyboards qualify, the most recently used one wins.

To keep a gaming layer hidden, select **Other layers** and leave **Include toggled layers** off. Use **Move To** to enter the gaming layer. Hold **Shift To** for a temporary symbols layer. The view disappears when you return to the gaming layer.

KeyHoarder checks the current layout, including unsaved edits. A layer can have both a permanent switch and a temporary hold, as on the Moonlander. The firmware reports the layer number without the triggering action, so the app checks the keys held during the change. Ambiguous cases such as a macro and a one shot targeting the same locked layer can stay hidden.

## Typing speed

**While typing** shows a graph once you type three characters within two seconds and hides it three seconds after you stop. Adjust **Show after** from 1 to 10 characters and **Hide after** from 1 to 30 seconds. **Always** keeps the graph visible while a keyboard is connected.

Each keyboard has its own history. The graph follows the most recent typist and estimates words per minute (WPM) from printable key presses, including spaces. Five characters count as one word. Modifiers, shortcuts and navigation keys do not add words. The estimate uses your keyboard layout, so it can differ from the text an app receives, especially with dual action keys, macros and key repeat.

| Calculation | What happens during a pause |
| --- | --- |
| **Bursts** (default) | A pause of three seconds starts a new measurement and leaves a gap on the graph. |
| **Continuous** | Pauses count towards elapsed time, so speed falls towards zero. |
| **Active time** | The graph keeps the last reading and skips pauses of three seconds or longer. |

Use the **Rolling window** slider to choose how many seconds go into each reading, from 3 to 10. Shorter windows react faster. **Graph history** sets how much of the graph stays on screen, from 30 to 120 seconds. The defaults are 5 and 60 seconds respectively.

## Keystrokes

Choose **Shortcuts** to show combinations and special keys, or **All keys** to include ordinary typing. The display follows your keyboard layout. It cannot tell when an app is asking for a password.

**Maximum shown** sets the limit from 1 to 10 and defaults to 1. Keys stay the same size as you type or switch between **Shortcuts** and **All keys**. New entries appear on the right. Longer shortcuts take up more space, so you may see fewer entries than the limit. The oldest entry disappears as a whole. Drag a corner to give longer sequences more room.

**⌃ + ⇧ + P** means **Ctrl + Shift + P** and counts as one shortcut. **⌥** means Alt or Option. The system key uses **⌘** on macOS, a window on Windows and **◇** for Super on Linux. A single keycap showing **⇧ L3** means layer 3 is active while you hold the key.

**Hide after** starts when you release each key and ranges from 500 to 10,000 ms. The default is 2,000 ms.

## Appearance and displays

Select a view in the diagram or use its tab. Each view has its own monitor, appearance and timing settings. On wide windows the diagram stays visible as you scroll through the settings. Dimmed examples let you position a view before enabling it.

Click empty space to centre the selected view there. Hold **Shift** while dragging to disable snapping. Arrow keys move the view one pixel at a time. **Shift + Arrow** moves it ten pixels.

**Reset position** restores the selected view’s position and width on the screen you’re editing. **Restore defaults** switches that view off and resets its settings and positions on every screen. The other views keep their settings.

![Overlay editor with landscape and portrait monitors and separate controls for Layer view](images/overlay-settings.png)

| View | Initial position | Width | Background |
| --- | --- | --- | --- |
| Layer view | Bottom centre | 40% | None |
| Typing speed | Top right | 18% | Theme |
| Keystrokes | Bottom left | 20% | None |

Drag a corner in the diagram to resize a view from 10% to 100% of the screen width. Adjust **Opacity** under **Appearance**. Each view starts at 85% opacity. **None** removes the panel, **Theme** follows the app colours and **Custom** lets you choose a background. A panel on Layer view also shows the layer number and name.

## Multiple monitors

Leave **Monitor** on **Follow Cursor** to move a view with the pointer. Under **Layout for**, choose each screen in turn and arrange the views. For example, you can put the speed graph in the top right on a wide screen and make it larger and centred on a portrait screen. **Preview for 3s** shows the layout on the screen you’re editing, even if the pointer is elsewhere.

KeyHoarder remembers each view’s position and width separately for each monitor. Appearance, timing and typing settings apply to that view on all monitors. To keep a view on one screen, set **Monitor** to **Primary** or select a specific monitor. The diagram shows views that follow the cursor and any views pinned to that screen.

You can connect or disconnect monitors while the app is running. If a pinned screen disconnects, the view uses the primary screen’s layout until the original screen returns. If the desktop reports no primary screen, KeyHoarder uses the screen with the most pixels.

On MangoWM, KeyHoarder checks which monitor contains the cursor. Other Wayland compositors may choose the screen themselves. If the desktop hides the cursor location and two screens have the same logical size, pin the view to a monitor for predictable placement.

## Timing

**Delay**, **Fade in** and **Fade out** start at **Instant** for each view. Delay ranges from 0 to 5,000 ms and each fade from 0 to 1,000 ms. Hold **Shift** while dragging for finer control. A fade starts once the first frame is ready.

To skip brief layer changes, choose **Other layers** and set **Delay** to 300 ms. Returning to the default layer within 300 ms cancels the pending view. For keystrokes, keep the delay shorter than **Hide after** to see short taps.

### The overlay still fades on Instant

Some desktop environments animate windows as they open or close. On Wayland, the overlay uses the namespace `keyhoarder-overlay` and may use `keyhoarder-overlay-2` and `keyhoarder-overlay-3` on additional displays.

On MangoWM, add this [layer rule](https://mangowm.github.io/docs/wm/window-management/rules/) to `~/.config/mango/config.conf` and reload the configuration.

```ini
layer_rule=layer_name:^keyhoarder-overlay(-[23])?$,no_animation:1
```

## Use the system tray

Select **Hide to tray** beside **Minimise** in the title bar. Right click the tray icon and open **Overlay** to check the current keyboard or why the overlay is hidden. Choose **Open KeyHoarder** to restore the window or **Quit KeyHoarder** to stop the app and all views.

To run in the background at sign in, enable **Start at login** and **Start in tray** in [desktop settings](../apps/configurator/README.md#desktop-settings). For a single launch, use `--start-in-tray`.
