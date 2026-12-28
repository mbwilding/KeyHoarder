use rune_i18n::I18n;
use std::sync::LazyLock;

include!(concat!(env!("OUT_DIR"), "/i18n.rs"));

pub(crate) static LANGUAGE: LazyLock<I18n> = LazyLock::new(|| {
    let language = I18n::new(&CATALOG);
    let preferred = rune_i18n::system_languages();
    language.set_locale(language.negotiate(preferred.iter().map(String::as_str)));
    language
});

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
