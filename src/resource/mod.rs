//! Scenes, resources and config files: Godot's text formats (`.tscn`,
//! `.tres`, `project.godot`, `.import`, `.cfg`).
//!
//! The parser is a translation of Godot 4.8's `VariantParser` and of the
//! loaders that use it (`ResourceLoaderText` for scenes and resources,
//! `ConfigFile` for the others), so it rejects what Godot rejects, with
//! Godot's message, at the line Godot gives. Like the GDScript tree, the
//! tree is lossless: every byte of the file, comments and whitespace
//! included, is in it.
//!
//! ```
//! let tree = gdsyntax::resource::parse(
//!     "[gd_scene format=3]\n\n\
//!      [ext_resource type=\"Script\" path=\"res://player.gd\" id=\"1\"]\n\n\
//!      [node name=\"Player\" type=\"CharacterBody2D\"]\n\
//!      script = ExtResource(\"1\")\n",
//! );
//! assert!(tree.errors().is_empty());
//! let node = tree.file().sections().find(|s| s.name().as_deref() == Some("node")).unwrap();
//! assert_eq!(node.field_str("type").as_deref(), Some("CharacterBody2D"));
//! let script = node.property("script").unwrap();
//! assert_eq!(script.ext_resource_id().as_deref(), Some("1"));
//! ```
//!
//! Godot stops loading a file at its first error, so [`ResourceTree::errors`]
//! has one error at most. Three differences with what Godot prints:
//!
//! - Where Godot loses the message (an error in a node's property prints
//!   "Parse error"; an unexpected end of file often prints nothing), the
//!   message here is the one Godot computed, or "Unexpected end of file".
//! - Checks that need the engine or the project are not done: whether a
//!   class exists (`Object(...)`, `[sub_resource type=...]`), whether a file
//!   exists (`[ext_resource]`, `Resource(...)`), and base64 in
//!   `PackedByteArray`.
//! - A `SubResource` id that no `[sub_resource]` before it declares is an
//!   error, "Unknown sub-resource id: ..."; Godot fails there without a
//!   message.

mod ast;
mod lexer;
mod parser;

pub use ast::{AstNode, Entry, Field, File, Header, Property, Section, Value};

use crate::SyntaxError;
use crate::text::{LineIndex, line_methods};

macro_rules! resource_kinds {
    ($($(#[$doc:meta])* $kind:ident,)*) => {
        /// A token or node kind of a resource tree. Kinds before
        /// [`ResourceKind::FILE`] are tokens.
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u16)]
        pub enum ResourceKind {
            $($(#[$doc])* $kind,)*
        }

        const ALL: &[ResourceKind] = &[$(ResourceKind::$kind,)*];
    };
}

resource_kinds! {
    // ---- Trivia ----
    /// Spaces, tabs, `\r`: any character up to the space.
    WHITESPACE,
    /// `\n`
    LINE_BREAK,
    /// `; comment`
    COMMENT,
    /// A UTF-8 byte order mark at the start of the file.
    BYTE_ORDER_MARK,

    // ---- Tokens ----
    L_BRACKET,
    R_BRACKET,
    L_PAREN,
    R_PAREN,
    L_BRACE,
    R_BRACE,
    COLON,
    COMMA,
    PERIOD,
    EQUAL,
    IDENTIFIER,
    /// `"..."`
    STRING,
    /// `&"name"`
    STRING_NAME,
    INT,
    FLOAT,
    /// `#ff8800`
    COLOR,
    /// A property's key, read raw: `theme_override_colors/font_color`.
    /// Whitespace or a comment can split a key into several `KEY` tokens.
    KEY,
    /// The raw name of a `ConfigFile` section, between `[` and `]`.
    SECTION_NAME,
    /// Text Godot cannot read, and text after an error.
    ERROR_TOKEN,

    // ---- Nodes ----
    /// The whole file.
    FILE,
    /// A tag and the properties after it.
    SECTION,
    /// `[name field=value ...]`
    HEADER,
    /// `field=value` in a header.
    FIELD,
    /// `key = value` after a header.
    PROPERTY,
    /// A number, string, StringName, color, `true`, `false`, `null`, `inf`
    /// or `nan`.
    LITERAL,
    /// `Name(...)`: `Vector2(1, 2)`, `ExtResource("1")`, `NodePath("a")`,
    /// `Array[int]([1])`, `Object(Node, "a": 1)`...
    CONSTRUCTOR,
    /// The type of a typed `Array` or `Dictionary`, or of an `Object`.
    TYPE,
    /// `[a, b]`
    ARRAY,
    /// `{ "a": 1 }`
    DICTIONARY,
    /// `key: value` in a dictionary or an `Object`.
    ENTRY,
    /// The text after an error, up to the next tag.
    ERROR,
}

impl ResourceKind {
    pub fn is_trivia(self) -> bool {
        matches!(
            self,
            ResourceKind::WHITESPACE
                | ResourceKind::LINE_BREAK
                | ResourceKind::COMMENT
                | ResourceKind::BYTE_ORDER_MARK
        )
    }

    pub fn is_token(self) -> bool {
        self < ResourceKind::FILE
    }

    pub fn from_raw(raw: u16) -> Option<ResourceKind> {
        ALL.get(raw as usize).copied()
    }
}

impl From<ResourceKind> for rowan::SyntaxKind {
    fn from(kind: ResourceKind) -> Self {
        rowan::SyntaxKind(kind as u16)
    }
}

/// The rowan language tag for resource trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Resource {}

impl rowan::Language for Resource {
    type Kind = ResourceKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> ResourceKind {
        ResourceKind::from_raw(raw.0).expect("a tree only holds kinds gdsyntax created")
    }

    fn kind_to_raw(kind: ResourceKind) -> rowan::SyntaxKind {
        kind.into()
    }
}

/// A node of a lossless resource tree.
pub type SyntaxNode = rowan::SyntaxNode<Resource>;
/// A token of a lossless resource tree.
pub type SyntaxToken = rowan::SyntaxToken<Resource>;

/// A parsed scene, resource or config file.
pub struct ResourceTree {
    source: String,
    root: SyntaxNode,
    error: Option<(usize, usize, String)>,
    lines: LineIndex,
}

/// Parse a scene or resource (`.tscn`, `.tres`, `.scn` saved as text), as
/// `ResourceLoaderText` loads it.
pub fn parse(source: impl Into<String>) -> ResourceTree {
    build(source.into(), parser::Format::Resource)
}

/// Parse a `ConfigFile`: `project.godot`, `.import` files, `.cfg` files,
/// `export_presets.cfg`. Their sections are `[anything]`, read raw.
///
/// Godot counts the lines of a config file from 0 in its messages; the
/// positions here count from 1, like every position in gdsyntax.
pub fn parse_config(source: impl Into<String>) -> ResourceTree {
    build(source.into(), parser::Format::Config)
}

fn build(source: String, format: parser::Format) -> ResourceTree {
    let parsed = parser::parse(&source, format);
    ResourceTree {
        root: SyntaxNode::new_root(parsed.green),
        error: parsed.error,
        lines: LineIndex::new(&source),
        source,
    }
}

line_methods!(ResourceTree);

impl ResourceTree {
    /// The root `FILE` node.
    pub fn root(&self) -> &SyntaxNode {
        &self.root
    }

    /// The root as a typed [`File`].
    pub fn file(&self) -> File {
        File::cast(self.root.clone()).expect("the root is always a FILE")
    }

    pub fn has_errors(&self) -> bool {
        self.error.is_some()
    }

    /// Godot's error, if the file has one: Godot stops at the first.
    pub fn errors(&self) -> Vec<SyntaxError> {
        self.error
            .iter()
            .map(|(start, end, message)| self.syntax_error(*start, *end, message))
            .collect()
    }
}

#[cfg(test)]
mod tests;
