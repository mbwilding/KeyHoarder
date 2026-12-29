use super::{controls, surface};
use crate::app::State;
use crate::ui::theme::{self, Palette};
use rune::{El, text};

#[derive(Clone, Copy)]
pub enum Mode {
    Virtual,
    Install,
}

pub fn back(s: &mut State) -> bool {
    s.ui.model_search = rune::TextEdit::new("");
    s.ui.model_brand.take().is_some()
}

pub fn choices(s: &State, p: &Palette, list: El, mode: Mode) -> El {
    let models: Vec<_> = match mode {
        Mode::Virtual => keyboards::ALL.iter().map(|board| (board, None)).collect(),
        Mode::Install => keyboards::ALL
            .iter()
            .filter_map(|board| {
                let target = firmware_installer::targets().find(|t| t.keyboard == board);
                (target.is_some() || firmware_installer::uf2::halves(board).is_some())
                    .then_some((board, target))
            })
            .collect(),
    };
    let vendor = s.ui.model_brand;
    let query = s.ui.model_search.text.trim().to_lowercase();
    let search = controls::field(
        p,
        "model-search",
        if vendor.is_some() {
            tr!("catalogue.search_models")
        } else {
            tr!("catalogue.search_brands_or_models")
        },
        &s.ui.model_search,
        0.,
        |s| &mut s.ui.model_search,
        |_| {},
    )
    .w_full();
    let mut list = list.child(if crate::ui::narrow() {
        search.h(42.)
    } else {
        search
    });
    if vendor.is_none() && query.is_empty() {
        list = list.child(
            text(tr!("catalogue.choose_a_brand"))
                .font(theme::STRONG)
                .color(p.soft),
        );
        for models in models.chunk_by(|a, b| a.0.vendor == b.0.vendor) {
            let first = models[0].0;
            let names = models
                .iter()
                .take(3)
                .map(|(b, _)| {
                    b.display_name
                        .strip_prefix(b.brand)
                        .unwrap_or(b.display_name)
                        .trim_start()
                })
                .collect::<Vec<_>>()
                .join(", ");
            let count = models.len();
            let button = if count == 1 {
                tr!("catalogue.1_model").into()
            } else {
                tr!("catalogue.count_models", count = count)
            };
            list = list.child(surface::keyboard_entry(
                p,
                &format!("brand/{}", first.vendor),
                Some(first),
                first.brand,
                &names,
                &button,
                move |s| s.ui.model_brand = Some(first.vendor),
            ));
        }
        return list;
    }
    let mut found = false;
    for (board, target) in models {
        if vendor.is_some_and(|v| v != board.vendor) {
            continue;
        }
        let terms = format!(
            "{} {} {} {}",
            board.vendor, board.brand, board.display_name, board.model
        )
        .to_lowercase();
        if !query.split_whitespace().all(|word| terms.contains(word)) {
            continue;
        }
        if !found {
            let title = if vendor.is_some() {
                tr!("catalogue.board_brand_models", board_brand = board.brand)
            } else {
                tr!("catalogue.search_results").into()
            };
            list = list.child(text(title).font(theme::STRONG).color(p.soft));
        }
        found = true;
        list = list.child(if let Some(target) = target {
            surface::keyboard_entry(
                p,
                &format!("stock-{}", target.firmware.artifact),
                Some(board),
                board.display_name,
                target.profile.description,
                tr!("catalogue.select"),
                move |s| s.select_install(target, false),
            )
        } else if matches!(mode, Mode::Install) {
            surface::keyboard_entry(
                p,
                &format!("stock-{}-{}", board.vendor, board.model),
                Some(board),
                board.display_name,
                "nice!nano v2 · S140 6.1.1 · UF2",
                tr!("catalogue.select"),
                move |s| s.open_nano(board),
            )
        } else {
            surface::keyboard_entry(
                p,
                &format!("virtual/{}/{}", board.vendor, board.model),
                Some(board),
                board.display_name,
                &tr!("catalogue.count_keys", count = board.keys.len()),
                tr!("catalogue.add"),
                move |s| s.add_virtual(board),
            )
        });
    }
    if found {
        list
    } else {
        list.child(surface::note(p, tr!("catalogue.no_matching_keyboards")).key("model-empty"))
    }
}
