use configurator::{State, app_spec, ui::theme::Theme};
use std::{fs, path::Path};

fn scenes() -> impl Iterator<Item = (&'static str, State)> {
    app_spec().scenes.iter().filter_map(|&(name, setup)| {
        if name.contains('/') {
            return None;
        }
        let mut state = State::new();
        state.manager.appearance = Theme::Dark;
        setup(&mut state);
        if state
            .sessions()
            .any(|s| s.ready().and_then(|kb| kb.layout) != Some(&keyboards::DYGMA_DEFY))
        {
            return None;
        }
        Some((name, state))
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let output = Path::new("docs/images");
    fs::create_dir_all(output)?;
    let mut count = 0;
    for (name, state) in scenes() {
        let file = output.join(format!("{name}.png"));
        app_spec()
            .with_state(state)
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
        count += 1;
    }
    println!("Captured {count} screenshots in {}", output.display());
    Ok(())
}

#[test]
fn screenshots_use_unique_names_and_virtual_defy_sessions() {
    let mut names = std::collections::HashSet::new();
    let mut pages = Vec::new();
    for (name, state) in scenes() {
        assert!(names.insert(name), "Duplicate screenshot {name}");
        pages.push(state.page);
        for session in state.sessions() {
            assert!(session.simulated(), "{name}");
            assert_eq!(
                session.ready().unwrap().layout,
                Some(&keyboards::DYGMA_DEFY)
            );
        }
    }
    assert!(
        configurator::Page::ALL
            .iter()
            .all(|page| pages.contains(page))
    );
    assert!(names.contains("defy"));
}
