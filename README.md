# gdsyntax

A GDScript parser for the [gdsuite](https://github.com/q-rault/gdsuite) tools, translated from Godot 4.8's own tokenizer and parser. It accepts and rejects what Godot does, with Godot's error messages, and its tree is lossless: every byte of the file, comments and whitespace included, is in the tree.

```rust
use gdsyntax::ast::Member;

let tree = gdsyntax::parse("extends Node\n\n\nfunc _ready() -> void:\n\tprint(\"hi\")\n");
assert!(tree.errors().is_empty());
assert_eq!(tree.root().to_string(), tree.source());

for member in tree.file().members() {
    if let Member::Func(func) = member {
        println!("func {}", func.name().unwrap().text());
    }
}
```

- `parse` returns the tree and the errors, in the order Godot reports them. Lines and columns are 1-based, and columns count characters, not bytes. `position` and `offset` convert between byte offsets and positions, and `lines`, `line_text` and `line_range` give each line without its line break.
- `ast` gives typed access to the whole tree: declarations, statements, expressions, match patterns and annotations, with typed operators. Every accessor returns an `Option`, because a file with errors still has a tree; code the parser could not read is kept in `Error` nodes.
- `literal` decodes literal values the way Godot does: string escapes, raw strings, `&"name"`, `^"path"`, and hexadecimal, binary and `1_000` numbers.
- The tree is a [`rowan`](https://crates.io/crates/rowan) tree; `gdsyntax::rowan` re-exports the version it uses.
- `parse_bytes` reads a file's bytes: a script that is not valid UTF-8 gets Godot's error, and the rest is still parsed.
- `resource` parses scenes and resources (`.tscn`, `.tres`) and config files (`project.godot`, `.import`, `.cfg`) the way Godot's `VariantParser` and `ConfigFile` do, with Godot's errors and a lossless tree: `resource::parse`, `resource::parse_config`.
- `shader` parses `.gdshader` files (and `.gdshaderinc` with `shader::parse_include`) the way Godot's `ShaderLanguage` does: the first syntax error with Godot's message and line, render and stencil modes checked against Godot's tables, and a lossless tree with typed access to uniforms, varyings, constants, structs and functions. Types and names are not checked, and a file with preprocessor directives (`#include`, `#define`, ...) gets no errors, since only the expanded code can be checked.
- `project` reads which file of a Godot project uses which (`extends`, `preload`/`load`, `class_name`s and autoloads used by name, uids, scenes' `ext_resource`s) and answers what a change can reach: `Graph::build(root).dependents_of(&changed)`. gdtest picks the tests to run with it, and the gdsuite editor addon the scripts to compile-check again.

## What it checks

Syntax only. Godot's parser also reports some errors that need scope information, such as a name declared twice. Those are left to Godot itself; [`tests/godot/semantic-errors.txt`](tests/godot/semantic-errors.txt) lists them. Godot's check for identifiers that look like keywords is not ported either. Nesting deeper than 256 levels is reported as an error, so deeply nested input cannot overflow the stack.

## How it is tested

- **Godot's own test scripts** for 4.7 and 4.8 (in `tests/godot`): every script Godot parses parses with no error, and every script Godot rejects gets Godot's first error message, apart from the cases above.
- **Real projects**: `GDSYNTAX_CORPUS=<folders> cargo test -p gdsyntax --test corpus` checks that every file round-trips and parses without errors.
- **Typed tree**: on every valid script, every node of the tree is reachable through `ast` alone (`tests/typed_tree.rs`; it also runs on `GDSYNTAX_CORPUS`).
- **Against Godot on broken copies of real files**: `just script-differential`, `just resource-differential` and `just shader-differential` break copies of real files at random, load them in Godot and check that gdsyntax reports Godot's error, on the same line. On 3,000 broken scripts from Godot's demo projects, every syntax error was Godot's, with no false error.
- **Broken input**: random edits to valid files must never make the parser panic, hang or lose a byte.

## Keeping up with Godot

[`godot.toml`](godot.toml) pins the Godot release gdsyntax follows (now `4.8-stable`). `just godot-sync check` fails when the copied test scripts or identifier tables differ from that release, or when a newer stable release changed Godot's tokenizer, parser, identifier tables or test scripts; CI runs it every week. `just godot-sync update` copies a newer release's test scripts and tables, moves the pin, and shows what changed in the files to port.

## License

Licensed under either of [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option. The tokenizer and parser follow Godot's, which is MIT-licensed ([Godot's license](tests/godot/LICENSE.txt)).
