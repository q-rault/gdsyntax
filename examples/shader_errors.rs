//! Print the first error gdsyntax finds in shaders, one line per file:
//! `path<TAB>line<TAB>message`, with an empty line and message when the
//! file has none. Used by `scripts/shader_differential.py` to compare with
//! Godot.
//!
//! ```sh
//! cargo run --example shader_errors -- water.gdshader
//! ```

fn main() {
    for path in std::env::args().skip(1) {
        let Ok(source) = std::fs::read_to_string(&path) else {
            eprintln!("{path}: not readable as UTF-8");
            continue;
        };
        let tree = if path.ends_with(".gdshaderinc") {
            gdsyntax::shader::parse_include(source.as_str())
        } else {
            gdsyntax::shader::parse(source.as_str())
        };
        assert_eq!(
            tree.root().to_string(),
            source,
            "{path}: the tree is not lossless"
        );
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
