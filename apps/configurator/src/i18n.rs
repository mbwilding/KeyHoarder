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
        .load_json(0, include_str!("../locales/app/en.json"))
        .unwrap();
    TEST_CATALOG
        .load_json(de, r#"{"language.label":"Sprache"}"#)
        .unwrap();
    language.set_locale(de);
    assert_eq!(language.text(key("tray.open")), "Open KeyHoarder");
    assert_eq!(
        language.format(key("units.milliseconds"), &[("ms", &10)]),
        "10 ms"
    );
    assert_eq!(language.text(key("language.label")), "Sprache");
}

#[test]
fn translations_preserve_the_product_name_and_placeholders() {
    fn tokens(text: &str) -> Vec<&str> {
        let mut tokens: Vec<_> = text
            .split("{{")
            .skip(1)
            .map(|s| s.split_once("}}").unwrap().0)
            .collect();
        tokens.extend(text.matches("KeyHoarder"));
        tokens.extend(text.matches("keyhoarder.com"));
        tokens.sort_unstable();
        tokens
    }

    let language = I18n::new(&CATALOG);
    for &name in KEYS {
        let key = key(name);
        let expected = tokens(language.text_in(0, key));
        for (index, locale) in language.locales().iter().enumerate().skip(1) {
            let text = language.text_in(index, key);
            assert_eq!(tokens(text), expected, "{}: {name}", locale.tag());
        }
    }
}
