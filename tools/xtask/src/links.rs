use crate::Result;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Component, Path, PathBuf},
};

const TOP: [&str; 4] = [
    "README.md",
    "CONTRIBUTING.md",
    "apps/configurator/README.md",
    "apps/configurator/assets/icons/README.md",
];

struct Link {
    start: usize,
    end: usize,
}

fn documents(root: &Path) -> Result<Vec<PathBuf>> {
    let mut files: Vec<PathBuf> = TOP.iter().map(|name| root.join(name)).collect();
    let mut stack = vec![root.join("docs")];
    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                files.push(path);
            }
        }
    }
    files.retain(|f| f.exists());
    files.sort();
    Ok(files)
}

fn fenced(text: &str) -> Vec<bool> {
    let mut inside = false;
    text.lines()
        .map(|line| {
            if line.trim_start().starts_with("```") {
                inside = !inside;
                true
            } else {
                inside
            }
        })
        .collect()
}

fn targets(text: &str) -> Vec<Link> {
    let fences = fenced(text);
    let mut links = Vec::new();
    let mut offset = 0;
    for (line, &skip) in text.split_inclusive('\n').zip(fences.iter()) {
        if !skip {
            let mut code = false;
            let bytes = line.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                match bytes[i] {
                    b'`' => code = !code,
                    b']' if !code && bytes.get(i + 1) == Some(&b'(') => {
                        let start = i + 2;
                        if let Some(len) = line[start..].find(')') {
                            links.push(Link {
                                start: offset + start,
                                end: offset + start + len,
                            });
                            i = start + len;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            if line.starts_with('[')
                && let Some(colon) = line.find("]: ")
            {
                let start = colon + 3;
                let end = line.trim_end().len();
                if start < end {
                    links.push(Link {
                        start: offset + start,
                        end: offset + end,
                    });
                }
            }
        }
        offset += line.len();
    }
    links
}

fn external(target: &str) -> bool {
    target.contains("://") || target.starts_with("mailto:")
}

fn normalise(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Some(out)
}

fn slug(heading: &str) -> String {
    let mut out = String::new();
    for c in heading.trim().chars().flat_map(char::to_lowercase) {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if c == ' ' {
            out.push('-');
        }
    }
    out
}

fn anchors(text: &str) -> Vec<String> {
    let fences = fenced(text);
    let mut seen: HashMap<String, usize> = HashMap::new();
    let mut out = Vec::new();
    for (line, &skip) in text.lines().zip(fences.iter()) {
        let hashes = line.bytes().take_while(|&b| b == b'#').count();
        if skip || hashes == 0 || hashes > 6 || line.as_bytes().get(hashes) != Some(&b' ') {
            continue;
        }
        let plain: String = line[hashes..]
            .replace("**", "")
            .chars()
            .filter(|&c| c != '`')
            .collect();
        let base = slug(&plain);
        let count = seen.entry(base.clone()).or_default();
        out.push(if *count == 0 {
            base.clone()
        } else {
            format!("{base}-{count}")
        });
        *count += 1;
    }
    out
}

pub fn check(root: &Path) -> Result<()> {
    let mut cache: BTreeMap<PathBuf, Vec<String>> = BTreeMap::new();
    let mut failures = Vec::new();
    let mut total = 0;
    for file in documents(root)? {
        let text = fs::read_to_string(&file)?;
        let dir = file.parent().unwrap_or(root);
        let name = file.strip_prefix(root).unwrap_or(&file).to_path_buf();
        for link in targets(&text) {
            let target = &text[link.start..link.end];
            if external(target) {
                continue;
            }
            total += 1;
            let (path, anchor) = target.split_once('#').unwrap_or((target, ""));
            let resolved = if path.is_empty() {
                Some(file.clone())
            } else {
                normalise(&dir.join(path))
            };
            let line = text[..link.start].lines().count();
            let Some(resolved) = resolved.filter(|p| p.starts_with(root) && p.exists()) else {
                failures.push(format!("{}:{line}: missing {target}", name.display()));
                continue;
            };
            if anchor.is_empty() || resolved.extension().is_none_or(|e| e != "md") {
                continue;
            }
            if !cache.contains_key(&resolved) {
                cache.insert(resolved.clone(), anchors(&fs::read_to_string(&resolved)?));
            }
            if !cache[&resolved].iter().any(|a| a == anchor) {
                failures.push(format!(
                    "{}:{line}: missing anchor {target}",
                    name.display()
                ));
            }
        }
    }
    for failure in &failures {
        println!("{failure}");
    }
    if !failures.is_empty() {
        return Err(format!("{} of {total} local links unresolved", failures.len()).into());
    }
    println!("All {total} local links resolve.");
    Ok(())
}

fn relative(from: &Path, to: &Path) -> PathBuf {
    let from: Vec<_> = from.components().collect();
    let to: Vec<_> = to.components().collect();
    let common = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    let mut out = PathBuf::new();
    for _ in common..from.len() {
        out.push("..");
    }
    for part in &to[common..] {
        out.push(part);
    }
    out
}

fn moves(table: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let mut out = Vec::new();
    for (index, line) in fs::read_to_string(table)?.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((old, new)) = line.split_once('\t') else {
            return Err(format!("{}:{}: expected old<TAB>new", table.display(), index + 1).into());
        };
        out.push((PathBuf::from(old.trim()), PathBuf::from(new.trim())));
    }
    out.sort_by_key(|(old, _)| std::cmp::Reverse(old.components().count()));
    Ok(out)
}

pub fn rewrite(root: &Path, table: &Path) -> Result<()> {
    let moves = moves(table)?;
    let mut changed = 0;
    for file in documents(root)? {
        let text = fs::read_to_string(&file)?;
        let dir = file.parent().unwrap_or(root);
        let doc_dir = dir.strip_prefix(root)?.to_path_buf();
        let mut out = String::with_capacity(text.len());
        let mut last = 0;
        for link in targets(&text) {
            let target = &text[link.start..link.end];
            if external(target) || target.starts_with('#') {
                continue;
            }
            let (path, anchor) = match target.split_once('#') {
                Some((p, a)) => (p, Some(a)),
                None => (target, None),
            };
            let Some(resolved) = normalise(&doc_dir.join(path)) else {
                continue;
            };
            let Some((old, new)) = moves.iter().find(|(old, _)| resolved.starts_with(old)) else {
                continue;
            };
            let moved = new.join(resolved.strip_prefix(old)?);
            let mut replacement = relative(&doc_dir, &moved).to_string_lossy().into_owned();
            if path.ends_with('/') {
                replacement.push('/');
            }
            if let Some(anchor) = anchor {
                replacement.push('#');
                replacement.push_str(anchor);
            }
            out.push_str(&text[last..link.start]);
            out.push_str(&replacement);
            last = link.end;
            changed += 1;
        }
        if last != 0 {
            out.push_str(&text[last..]);
            fs::write(&file, out)?;
        }
    }
    println!("Rewrote {changed} links.");
    check(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_follow_github_rules() {
        assert_eq!(
            slug(" Guarded persistence installer"),
            "guarded-persistence-installer"
        );
        assert_eq!(slug(" CRC32 before start"), "crc32-before-start");
        assert_eq!(slug(" Stage 4 USB, CDC and HID"), "stage-4-usb-cdc-and-hid");
        let text = "# A\n## A\n```\n# B\n```\n## `C` and **D**\n";
        assert_eq!(anchors(text), ["a", "a-1", "c-and-d"]);
    }

    #[test]
    fn finds_inline_and_reference_targets_outside_code() {
        let text = "see [a](x.md#y) and `[b](no)`\n```\n[c](no)\n```\n[d]: ../z.rs\n";
        let found: Vec<_> = targets(text)
            .iter()
            .map(|l| &text[l.start..l.end])
            .collect();
        assert_eq!(found, ["x.md#y", "../z.rs"]);
    }

    #[test]
    fn check_reports_missing_files_and_anchors() {
        let root = std::env::temp_dir().join(format!("xtask-links-{}", std::process::id()));
        fs::create_dir_all(root.join("docs")).unwrap();
        fs::write(
            root.join("docs/a.md"),
            "# Real heading\n[ok](b.md#target)\n",
        )
        .unwrap();
        fs::write(
            root.join("docs/b.md"),
            "## Target\n[back](a.md#real-heading)\n",
        )
        .unwrap();
        check(&root).unwrap();
        fs::write(
            root.join("docs/b.md"),
            "## Target\n[x](a.md#gone) [y](../none.rs)\n",
        )
        .unwrap();
        let error = check(&root).unwrap_err().to_string();
        fs::remove_dir_all(&root).unwrap();
        assert!(error.starts_with("2 of 3"), "{error}");
    }

    #[test]
    fn relative_paths_climb_to_the_common_prefix() {
        assert_eq!(
            relative(Path::new("docs"), Path::new("crates/a/src/lib.rs")),
            PathBuf::from("../crates/a/src/lib.rs")
        );
        assert_eq!(
            relative(Path::new(""), Path::new("docs/x.md")),
            PathBuf::from("docs/x.md")
        );
    }
}
