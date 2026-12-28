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
    let (width, models): (f32, Vec<_>) = match mode {
        Mode::Virtual => (
            960.,
            keyboards::ALL.iter().map(|board| (board, None)).collect(),
        ),
        Mode::Install => (
            720.,
            firmware_installer::targets()
                .map(|target| (target.keyboard, Some(target)))
                .collect(),
        ),
    };
    let vendor = s.ui.model_brand;
    let query = s.ui.model_search.text.trim().to_lowercase();
    let search = controls::field(
        p,
        "model-search",
        if vendor.is_some() {
            "Search models"
        } else {
            "Search brands or models"
        },
        &s.ui.model_search,
        (crate::ui::room() - 2. * controls::GUTTER).min(width),
        |s| &mut s.ui.model_search,
        |_| {},
    );
    let mut list = list.child(if crate::ui::narrow() {
        search.h(42.)
    } else {
        search
    });
    if vendor.is_none() && query.is_empty() {
        list = list.child(text("Choose a brand").font(theme::STRONG).color(p.soft));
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
                "1 model".into()
            } else {
                format!("{count} models")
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
                format!("{} models", board.brand)
            } else {
                "Search results".into()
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
                "Select",
                move |s| s.select_install(target, false),
            )
        } else {
            surface::keyboard_entry(
                p,
                &format!("virtual/{}/{}", board.vendor, board.model),
                Some(board),
                board.display_name,
                &format!("{} keys", board.keys.len()),
                "Add",
                move |s| s.add_virtual(board),
            )
        });
    }
    if found {
        list
    } else {
        list.child(surface::note(p, "No matching keyboards.").key("model-empty"))
    }
}
