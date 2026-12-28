# Configurator translations

Rune reads the preferred languages on the desktop and in the browser. The first entry in `locales.json` is the fallback. Both builds embed the same catalogues.

To add a language, register its BCP 47 tag, ID and native name in `locales.json`. Add `app/<id>.json` with the keys you translated. Missing messages fall back to English.

Use `tr!("overlay.delay")` for a label or `tr!("units.milliseconds", ms = value)` for a template. The build checks message keys. Keep named placeholders such as `{{ms}}` intact. Translate entire sentences so the placeholder order can change.

Keep control IDs, shortcut codes, saved preferences, hardware identifiers, user text and the Wayland namespace independent of translations.
