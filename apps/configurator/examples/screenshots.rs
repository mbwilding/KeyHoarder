use configurator::{State, app_spec, ui::theme::Theme};
use std::{collections::HashSet, fs, path::Path};

const GALLERY: &[&str] = &[
    "welcome",
    "overlay",
    "overlay-views",
    "app-settings",
    "overlay-settings",
    "keyboard-menu",
    "defy",
    "live",
    "paint",
    "chords",
    "macro-keys",
    "wireless",
    "screens",
    "settings-backups",
    "install-source",
    "firmware",
];

fn scenes() -> Result<Vec<(&'static str, State)>, String> {
    let mut names = HashSet::new();
    let mut scenes = Vec::new();
    let spec = app_spec();
    for &name in GALLERY {
        let scene = match name {
            "defy" => "multi_actions",
            "live" => "expanded",
            _ => name,
        };
        let mut matches = spec.scenes.iter().filter(|(id, _)| *id == scene);
        let Some(&(_, setup)) = matches.next() else {
            return Err(format!("Missing scene {scene}"));
        };
        let mut state = State::new();
        state.manager.appearance = Theme::Dark;
        setup(&mut state);
        let board = if name == "screens" {
            &keyboards::FOOSTAN_CORNE_MINI_36
        } else {
            &keyboards::DYGMA_DEFY
        };
        if !names.insert(name)
            || matches.next().is_some()
            || state
                .sessions()
                .any(|s| !s.simulated() || s.ready().and_then(|kb| kb.layout) != Some(board))
        {
            return Err(format!("Duplicate or unexpected keyboard scene {name}"));
        }
        scenes.push((name, state));
    }
    Ok(scenes)
}

fn publish(staged: &Path, output: &Path) -> std::io::Result<()> {
    fs::create_dir_all(output)?;
    for name in GALLERY {
        let file = format!("{name}.png");
        fs::rename(staged.join(&file), output.join(&file))?;
    }
    for entry in fs::read_dir(output)? {
        let path = entry?.path();
        if path.extension().is_some_and(|ext| ext == "png")
            && path
                .file_stem()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s != "nice-view" && !GALLERY.contains(&s))
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let staged = Path::new("target/screenshots");
    fs::create_dir_all(staged)?;
    for (name, state) in scenes()? {
        let file = staged.join(format!("{name}.png"));
        if file.exists() {
            fs::remove_file(&file)?;
        }
        let mut spec = app_spec();
        match name {
            "overlay" => configurator::ui::overlay_snapshot(&mut spec, &keyboards::DYGMA_DEFY),
            "overlay-views" => configurator::ui::overlay_views_snapshot(&mut spec),
            "welcome" => spec.size = (1080., 444.),
            "keyboard-menu" => spec.size = (1080., 640.),
            "app-settings" => spec.size = (1080., 520.),
            "overlay-settings" => spec.size = (1560., 1100.),
            "live" => spec.size = (1280., 724.),
            "install-source" => spec.size = (940., 492.),
            "firmware" => spec.size = (944., 588.),
            "screens" => spec.size = (1360., 900.),
            "settings-backups" => spec.size = (1160., 668.),
            _ => spec.size = (1360., 1040.),
        }
        spec.with_state(state)
            .transparent(name == "overlay")
            .args([
                "--snap".into(),
                file.display().to_string(),
                "--settle".into(),
                "--scale".into(),
                "1".into(),
                "--theme".into(),
                "dark".into(),
            ])
            .try_run()
            .map_err(|error| format!("{} failed: {error}", file.display()))?;
        if fs::metadata(file)?.len() == 0 {
            return Err(format!("Empty screenshot {name}").into());
        }
    }
    publish(staged, Path::new("docs/images"))?;
    println!("Captured {} screenshots in docs/images", GALLERY.len());
    Ok(())
}

#[test]
fn screenshots_use_unique_names_and_virtual_sessions() {
    let scenes = scenes().unwrap();
    assert_eq!(scenes.len(), GALLERY.len());
    assert!(
        scenes
            .iter()
            .any(|(name, s)| *name == "defy" && s.sessions().count() == 1)
    );
}

#[test]
fn editor_examples_show_an_active_picker_and_held_keys() {
    use hid_reports::Key;

    let gallery = scenes().unwrap();
    let scene = |id: &str| &gallery.iter().find(|(name, _)| *name == id).unwrap().1;
    let editor = scene("defy");
    let keyboard = editor.ready().unwrap();
    let code = keyboard.key(editor.ui.layer, editor.ui.selected.unwrap());
    let [tap, hold, _, double_tap, _] = keyboard.slots(code);
    assert_eq!(
        [tap, hold, double_tap],
        [Key::Q as u16, Key::LShift as u16, Key::Esc as u16]
    );

    let live = scene("live");
    assert!(live.ui.expanded);
    let keyboard = live.ready().unwrap();
    assert_eq!(
        (0..keyboard.positions())
            .filter(|&i| keyboard.is_held(i))
            .count(),
        3
    );
}

#[test]
fn macro_example_matches_the_guide() {
    let (_, state) = scenes()
        .unwrap()
        .into_iter()
        .find(|(name, _)| *name == "macro-keys")
        .unwrap();
    assert!(state.ui.macro_open);
    let program = &state.ready().unwrap().macros[state.ui.macro_index];
    assert_eq!(
        configurator::ui::pages::macros::summary(program),
        "()[Left]"
    );
}

#[test]
fn publish_removes_retired_screenshots_only() {
    let dir = std::env::temp_dir().join(format!("gallery-{}", std::process::id()));
    let staged = dir.join("staged");
    fs::create_dir_all(&staged).unwrap();
    for name in GALLERY {
        fs::write(staged.join(format!("{name}.png")), "new").unwrap();
    }
    fs::write(dir.join("manager.png"), "stale").unwrap();
    fs::write(dir.join("keep.svg"), "other").unwrap();
    fs::write(dir.join("nice-view.png"), "firmware").unwrap();
    publish(&staged, &dir).unwrap();
    assert!(dir.join("nice-view.png").exists());
    assert!(dir.join("keep.svg").exists());
    assert!(!dir.join("manager.png").exists());
    assert!(dir.join("defy.png").exists());
    fs::remove_dir_all(dir).unwrap();
}
