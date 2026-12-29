use configurator::{State, app_spec, ui::theme::Theme};
use std::{collections::HashSet, fs, path::Path};

const GALLERY: &[&str] = &[
    "welcome",
    "overlay",
    "overlay-views",
    "app-settings",
    "overlay-settings",
    "home",
    "defy",
    "live",
    "paint",
    "chords",
    "macro-keys",
    "wireless",
    "settings-backups",
    "install-source",
    "firmware",
];

fn scenes() -> Result<Vec<(&'static str, State)>, String> {
    let mut names = HashSet::new();
    let mut scenes = Vec::new();
    for &(name, setup) in app_spec().scenes {
        if !GALLERY.contains(&name) {
            continue;
        }
        let mut state = State::new();
        state.manager.appearance = Theme::Dark;
        setup(&mut state);
        if !names.insert(name)
            || state.sessions().any(|s| {
                !s.simulated() || s.ready().and_then(|kb| kb.layout) != Some(&keyboards::DYGMA_DEFY)
            })
        {
            return Err(format!("Duplicate or non-virtual Defy scene {name}"));
        }
        scenes.push((name, state));
    }
    if let Some(missing) = GALLERY.iter().find(|name| !names.contains(**name)) {
        return Err(format!("Missing scene {missing}"));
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
                .is_some_and(|s| !GALLERY.contains(&s))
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
            "welcome" => spec.size = (1080., 392.),
            "home" => spec.size = (1080., 640.),
            "app-settings" => spec.size = (1080., 520.),
            "overlay-settings" => spec.size = (1560., 1100.),
            _ => {}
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
fn screenshots_use_unique_names_and_virtual_defy_sessions() {
    let scenes = scenes().unwrap();
    assert_eq!(scenes.len(), GALLERY.len());
    assert!(
        scenes
            .iter()
            .any(|(name, s)| *name == "defy" && s.sessions().count() == 1)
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
    publish(&staged, &dir).unwrap();
    assert!(dir.join("keep.svg").exists());
    assert!(!dir.join("manager.png").exists());
    assert!(dir.join("defy.png").exists());
    fs::remove_dir_all(dir).unwrap();
}
