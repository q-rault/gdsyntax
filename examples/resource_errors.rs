//! Print the first error gdsyntax finds in scenes, resources and config
//! files, one line per file: `path<TAB>line<TAB>message`, with an empty
//! line and message when the file has none. Used by
//! `scripts/resource_differential.py` to compare with Godot.
//!
//! ```sh
//! cargo run --example resource_errors -- scene.tscn project.godot
//! ```

fn main() {
    for path in std::env::args().skip(1) {
        let Ok(source) = std::fs::read_to_string(&path) else {
            eprintln!("{path}: not readable as UTF-8");
            continue;
        };
        let config = !(path.ends_with(".tscn") || path.ends_with(".tres"));
        let tree = if config {
            gdsyntax::resource::parse_config(source.as_str())
        } else {
            gdsyntax::resource::parse(source.as_str())
        };
        match tree.errors().first() {
            Some(error) => println!(
                "{path}\t{}\t{}",
                error.start.line,
                error.message.replace('\n', "\\n")
            ),
            None => println!("{path}\t\t"),
        }
    }
}
