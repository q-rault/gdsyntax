//! Checks gdsyntax on real Godot projects that are not part of the
//! repository. Point `GDSYNTAX_CORPUS` at one or more folders (separated
//! like `PATH`) and every script (`.gd`), scene or resource (`.tscn`,
//! `.tres`), config file (`project.godot`, `.import`, `.cfg`) and shader
//! (`.gdshader`, `.gdshaderinc`) under them
//! must:
//!
//! - round-trip byte for byte through the tree, and
//! - parse without errors, since real projects only contain code Godot
//!   loads. Folders known to hold invalid scripts on purpose can be left out
//!   with `GDSYNTAX_CORPUS_EXCLUDE`, a comma-separated list of path fragments.
//!
//! ```sh
//! GDSYNTAX_CORPUS=../my-game cargo test -p gdsyntax --test corpus -- --nocapture
//! ```
//!
//! Without the variable the test does nothing, so a clean checkout and CI
//! never depend on files outside the repository.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What a file is parsed as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Format {
    Script,
    Resource,
    Config,
    Shader,
    ShaderInclude,
}

fn format(path: &Path) -> Option<Format> {
    let name = path.file_name()?.to_str()?;
    match path.extension()?.to_str()? {
        "gd" => Some(Format::Script),
        "tscn" | "tres" => Some(Format::Resource),
        "import" | "cfg" => Some(Format::Config),
        "gdshader" => Some(Format::Shader),
        "gdshaderinc" => Some(Format::ShaderInclude),
        _ if name == "project.godot" => Some(Format::Config),
        _ => None,
    }
}

fn gd_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if path
                .file_name()
                .is_some_and(|name| name == ".godot" || name == ".git")
            {
                continue;
            }
            gd_files(&path, out);
        } else if format(&path).is_some() {
            out.push(path);
        }
    }
}

#[test]
fn corpus_round_trips_without_errors() {
    let Some(roots) = std::env::var_os("GDSYNTAX_CORPUS") else {
        eprintln!("GDSYNTAX_CORPUS is not set; skipping");
        return;
    };
    let exclude: Vec<String> = std::env::var("GDSYNTAX_CORPUS_EXCLUDE")
        .map(|v| v.split(',').map(|s| s.trim().replace('\\', "/")).collect())
        .unwrap_or_default();

    let mut files = Vec::new();
    for root in std::env::split_paths(&roots) {
        gd_files(&root, &mut files);
    }
    files.retain(|file| {
        let shown = file.to_string_lossy().replace('\\', "/");
        !exclude
            .iter()
            .any(|part| !part.is_empty() && shown.contains(part.as_str()))
    });
    assert!(!files.is_empty(), "no Godot files under GDSYNTAX_CORPUS");

    let mut failures = Vec::new();
    let mut counts = std::collections::BTreeMap::new();
    for file in &files {
        let Ok(source) = std::fs::read_to_string(file) else {
            continue; // Not UTF-8: Godot would not load it either.
        };
        let format = format(file).expect("only Godot files are collected");
        let start = Instant::now();
        let (text, errors) = match format {
            Format::Script => {
                let tree = gdsyntax::parse(source.as_str());
                (tree.root().to_string(), tree.errors())
            }
            Format::Resource => {
                let tree = gdsyntax::resource::parse(source.as_str());
                (tree.root().to_string(), tree.errors())
            }
            Format::Config => {
                let tree = gdsyntax::resource::parse_config(source.as_str());
                (tree.root().to_string(), tree.errors())
            }
            Format::Shader => {
                let tree = gdsyntax::shader::parse(source.as_str());
                (tree.root().to_string(), tree.errors())
            }
            Format::ShaderInclude => {
                let tree = gdsyntax::shader::parse_include(source.as_str());
                (tree.root().to_string(), tree.errors())
            }
        };
        let count: &mut (usize, usize, Duration) = counts.entry(format!("{format:?}")).or_default();
        count.0 += 1;
        count.1 += source.lines().count();
        count.2 += start.elapsed();
        if text != source {
            failures.push(format!(
                "{}: the tree does not reproduce the source",
                file.display()
            ));
        }
        for error in errors {
            failures.push(format!(
                "{}:{}: {}",
                file.display(),
                error.start.line,
                error.message
            ));
        }
    }
    for (format, (files, lines, elapsed)) in &counts {
        eprintln!("{format}: {files} files, {lines} lines, parsed in {elapsed:.1?}");
    }
    eprintln!("{} problems", failures.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
