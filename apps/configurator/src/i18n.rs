#![expect(
    clippy::useless_concat,
    reason = "Rune generates concat! for the single plural key"
)]

use rune_i18n::I18n;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub(crate) static LANGUAGE: I18n = I18n::new(&CATALOG);

pub(crate) fn language_name(locale: rune_i18n::LocaleInfo) -> Option<&'static str> {
    let name = locale.label().trim();
    (!name.is_empty() && !name.eq_ignore_ascii_case(locale.tag()) && name != locale.id())
        .then_some(name)
}

pub(crate) fn apply(choice: Option<usize>) {
    let locale = choice.unwrap_or_else(|| {
        let preferred = rune_i18n::system_languages();
        LANGUAGE.negotiate(preferred.iter().map(String::as_str))
    });
    LANGUAGE.set_locale(locale);
    #[cfg(target_arch = "wasm32")]
    if let Some(root) = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|doc| doc.document_element())
    {
        let _ = root.set_attribute("lang", LANGUAGE.info().tag());
    }
}

pub(crate) const fn key(name: &str) -> rune_i18n::Key {
    rune_i18n::Key::named(KEYS, name)
}

macro_rules! tr {
    ($key:literal) => {{
        const KEY: rune_i18n::Key = crate::i18n::key($key);
        crate::i18n::LANGUAGE.text(KEY)
    }};
    ($key:literal, $($name:ident = $value:expr),+ $(,)?) => {{
        const KEY: rune_i18n::Key = crate::i18n::key($key);
        crate::i18n::LANGUAGE.format(KEY, &[$((stringify!($name), &$value)),+])
    }};
}

#[test]
fn regional_english_and_unknown_languages_fall_back_to_english() {
    let language = I18n::new(&CATALOG);
    for preferred in [vec!["en-AU"], vec!["und"], vec![]] {
        let index = language.negotiate(preferred);
        assert_eq!(language.locales()[index].tag(), "en");
    }
    assert_eq!(
        language.format(key("units.milliseconds"), &[("ms", &10)]),
        "10 ms"
    );
}

#[test]
fn missing_messages_use_english_without_changing_the_language() {
    use rune_i18n::{Catalog, Messages};

    static PARTIAL: [Messages; LOCALES.len()] = [const { Messages::later() }; LOCALES.len()];
    static TEST_CATALOG: Catalog = Catalog::new(KEYS, PLURALS, &PLURAL_FORMS, &LOCALES, &PARTIAL);
    let language = I18n::new(&TEST_CATALOG);
    assert_eq!(language.locales()[0].id(), "en");
    let de = language.find_locale("de").unwrap();
    TEST_CATALOG
        .load_json(
            0,
            include_str!(concat!(env!("OUT_DIR"), "/locales/app/en.json")),
        )
        .unwrap();
    TEST_CATALOG
        .load_json(de, r#"{"language.label":"Sprache"}"#)
        .unwrap();
    language.set_locale(de);
    assert_eq!(
        language.text(key("tray.open")),
        format!("Open {}", crate::brand::NAME)
    );
    assert_eq!(
        language.format(key("units.milliseconds"), &[("ms", &10)]),
        "10 ms"
    );
    assert_eq!(language.text(key("language.label")), "Sprache");
}

#[test]
fn translated_symbols_have_glyphs_in_each_bundled_font() {
    let fonts: Vec<_> = crate::app_spec()
        .fonts
        .iter()
        .map(|bytes| {
            rune_font::FontRef::from_data(bytes)
                .unwrap()
                .cmap()
                .unwrap()
        })
        .collect();
    for locale in I18n::new(&CATALOG).locales() {
        let file = format!("locales/app/{}.json", locale.id());
        let messages: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for (key, text) in messages {
            for ch in text
                .chars()
                .filter(|ch| matches!(ch, '\u{2000}'..='\u{2bff}' | '\u{1f000}'..='\u{1faff}'))
            {
                assert!(
                    fonts.iter().all(|font| font.map(ch).is_some()),
                    "{file}: {key} uses unsupported {ch:?}"
                );
            }
        }
    }
}

#[test]
fn translations_preserve_placeholders_and_expand_branding() {
    fn tokens(text: &str) -> Vec<&str> {
        let mut tokens: Vec<_> = text
            .split("{{")
            .skip(1)
            .map(|s| s.split_once("}}").unwrap().0)
            .collect();
        tokens.sort_unstable();
        tokens
    }

    let language = I18n::new(&CATALOG);
    let english: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("../locales/app/en.json")).unwrap();
    for (index, locale) in language.locales().iter().enumerate() {
        let file = format!("locales/app/{}.json", locale.id());
        let messages: std::collections::BTreeMap<String, String> =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        for name in english.keys() {
            assert!(
                messages
                    .get(name)
                    .is_some_and(|text| !text.trim().is_empty()),
                "{file}: missing or empty translation for {name}"
            );
        }
        for (name, template) in messages {
            assert_eq!(tokens(&template), tokens(&english[&name]), "{file}: {name}");
            let expected = template
                .replace("{{app_name}}", crate::brand::NAME)
                .replace("{{app_domain}}", crate::brand::DOMAIN);
            assert_eq!(
                language.text_in(index, key(&name)),
                expected,
                "{file}: {name}"
            );
        }
    }
}
