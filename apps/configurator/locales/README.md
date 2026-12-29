# Configurator translations

Both builds embed the same catalogues. The language menu on Home lists native names and uppercase language codes from `locales.json` in file order. If a name is missing, the menu shows just the code. Automatic uses the preferred languages on the desktop or in the browser. Keep English first as the fallback.

To add a language, register its BCP 47 tag, ID and native name in `locales.json`. Add `app/<id>.json` with the keys you translated. The next build includes it in the menu. Keep IDs stable because the app saves the selected ID. Missing messages fall back to English.

Use `tr!("overlay.delay")` for a label or `tr!("units.milliseconds", ms = value)` for a template. The build checks message keys. Keep named placeholders such as `{{ms}}` intact. Translate entire sentences so the placeholder order can change.

Use `{{app_name}}` for the product name and `{{app_domain}}` for the website domain. The build fills these in from [brand.rs](../src/brand.rs) for every language. For example, `Open {{app_name}}` and `{{app_name}} {{version}} available` can place the name wherever it reads naturally. The app fills in `{{version}}` at runtime.

Keep message keys independent of the product name. Keep control IDs, shortcut codes, saved preferences, hardware identifiers, user text and the Wayland namespace independent of translations.
