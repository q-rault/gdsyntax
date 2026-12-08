//! Print the first error gdsyntax finds in scripts, one line per file:
//! `path<TAB>line<TAB>message`, with an empty line and message when the
//! file has none. Used by `scripts/script_differential.py` to compare with
//! Godot.
//!
//! ```sh
//! cargo run --example script_errors -- player.gd
//! ```

fn main() {
    for path in std::env::args().skip(1) {
        let Ok(bytes) = std::fs::read(&path) else {
            eprintln!("{path}: not readable");
            continue;
        };
        let tree = gdsyntax::parse_bytes(&bytes);
        assert_eq!(
            tree.root().to_string().as_bytes(),
            String::from_utf8_lossy(&bytes).as_bytes(),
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
