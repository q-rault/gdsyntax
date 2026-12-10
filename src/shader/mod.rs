//! Shaders (`.gdshader`, `.gdshaderinc`).
//!
//! The parser is a translation of Godot 4.8's `ShaderLanguage` tokenizer and
//! of the syntax its parser accepts, so a shader Godot rejects for its
//! syntax gets Godot's message at the line Godot gives. The tree is
//! lossless: comments, whitespace and preprocessor directives are in it.
//!
//! ```
//! let tree = gdsyntax::shader::parse(
//!     "shader_type canvas_item;\n\
//!      uniform vec4 tint : source_color = vec4(1.0);\n\
//!      void fragment() {\n\
//!          COLOR *= tint;\n\
//!      }\n",
//! );
//! assert!(tree.errors().is_empty());
//! assert_eq!(tree.shader_type().as_deref(), Some("canvas_item"));
//!
//! let tree = gdsyntax::shader::parse("shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0\n}\n");
//! let error = &tree.errors()[0];
//! assert_eq!(error.message, "Expected a ',' or ';'.");
//! assert_eq!(error.start.line, 4);
//! ```
//!
//! Godot stops at the first error, so [`ShaderTree::errors`] has one error
//! at most. What is not checked:
//!
//! - Types and names: an unknown identifier or function, a wrong argument
//!   type, an unknown render mode or a hint on the wrong type pass here.
//!   Where Godot rejects an empty expression by its type (`a = ;`), the
//!   message here is "Expected expression, found: ...".
//! - Preprocessor directives: in a shader with one (`#define`, `#if`,
//!   `#include`...), the code Godot compiles is not the file's, so there
//!   are no errors, only the tree. Godot's preprocessor removes comments
//!   first, and its "Block comment mismatch" is reported.

mod ast;
mod lexer;
mod parser;

pub use ast::{
    AstNode, Constant, Declarator, Function, Hint, Member, Param, ShaderFile, Struct, Uniform,
    Varying,
};

use crate::SyntaxError;
use crate::text::{LineIndex, line_methods};

macro_rules! shader_kinds {
    ($($(#[$doc:meta])* $kind:ident,)*) => {
        /// A token or node kind of a shader tree. Kinds before
        /// [`ShaderKind::SHADER`] are tokens.
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        #[repr(u16)]
        pub enum ShaderKind {
            $($(#[$doc])* $kind,)*
        }

        const ALL: &[ShaderKind] = &[$(ShaderKind::$kind,)*];
    };
}

shader_kinds! {
    // ---- Trivia ----
    /// Spaces, tabs, `\r`.
    WHITESPACE,
    /// `\n`
    LINE_BREAK,
    /// `// comment`
    COMMENT,
    /// `/* comment */`
    BLOCK_COMMENT,
    /// A preprocessor directive, `#define A 1`, with its `\` continuation
    /// lines.
    DIRECTIVE,
    /// A UTF-8 byte order mark at the start of the file.
    BYTE_ORDER_MARK,

    // ---- Tokens ----
    IDENTIFIER,
    /// `1`, `0xFF`
    INT,
    /// `1u`
    UINT,
    /// `1.0`, `2e3`, `1.5f`
    FLOAT,
    /// `"text"`, in `hint_enum`.
    STRING,
    /// `true`, `false`
    BOOLEAN,
    /// A data type: `void`, `float`, `vec3`, `mat4`, `sampler2D`...
    TYPE_KW,
    /// `lowp`, `mediump`, `highp`
    PRECISION_KW,
    /// `flat`, `smooth`
    INTERPOLATION_KW,
    /// A uniform hint: `source_color`, `hint_range`, `filter_linear`...
    HINT_KW,
    /// Any other reserved word: `shader_type`, `uniform`, `if`, `return`,
    /// `in`, `const`...
    KEYWORD,
    /// An operator, assignments included: `+`, `<=`, `+=`, `!`, `++`...
    OPERATOR,
    L_PAREN,
    R_PAREN,
    L_BRACKET,
    R_BRACKET,
    L_BRACE,
    R_BRACE,
    COMMA,
    SEMICOLON,
    COLON,
    QUESTION,
    PERIOD,
    /// Text Godot cannot tokenize.
    ERROR_TOKEN,

    // ---- Nodes ----
    /// The whole file.
    SHADER,
    /// `shader_type spatial;`
    SHADER_TYPE_DECL,
    /// `render_mode unshaded, cull_disabled;`
    RENDER_MODE_DECL,
    /// `stencil_mode read, compare_equal, 2;`
    STENCIL_MODE_DECL,
    /// `struct Light { vec3 color; float energy; };`
    STRUCT_DECL,
    /// `vec3 color;` in a struct.
    MEMBER_DECL,
    /// `uniform float speed : hint_range(0, 10) = 1.0;`
    UNIFORM_DECL,
    /// A hint after `:`: `hint_range(0, 10)`, `source_color`.
    HINT,
    /// `group_uniforms colors;`
    GROUP_UNIFORMS_DECL,
    /// `varying vec3 world_position;`
    VARYING_DECL,
    /// `const float SPEED = 2.0;`
    CONST_DECL,
    /// `void fragment() { ... }`, `float f(float x) { ... }`
    FUNCTION_DECL,
    /// `(in vec3 a, float b)`
    PARAM_LIST,
    /// `inout vec3 a`
    PARAM,
    /// `[4]`, `[]`
    ARRAY_SIZE,
    /// `{ ... }`
    BLOCK,
    /// `float a = 1.0, b;` in a function.
    VAR_DECL,
    /// A name of a declaration, with its size and value: `b[2] = {1, 2}`.
    DECLARATOR,
    IF_STMT,
    WHILE_STMT,
    DO_WHILE_STMT,
    FOR_STMT,
    SWITCH_STMT,
    /// `case 1: ...`
    CASE_CLAUSE,
    /// `default: ...`
    DEFAULT_CLAUSE,
    RETURN_STMT,
    DISCARD_STMT,
    BREAK_STMT,
    CONTINUE_STMT,
    /// An expression and its `;`, or `;` alone.
    EXPR_STMT,
    /// A number or `true`/`false`.
    LITERAL,
    /// A name: a variable, a constant, a built-in.
    NAME_REF,
    /// `(a + b)`
    PAREN_EXPR,
    /// `f(a)`, `vec3(1.0)`, `Light(c, e)`, `array.length()`
    CALL_EXPR,
    /// `(a, b)` of a call or a constructor.
    ARG_LIST,
    /// `float[2](a, b)`
    ARRAY_CONSTRUCTOR,
    /// `{a, b}`
    INITIALIZER_LIST,
    /// `a.xyz`
    MEMBER_EXPR,
    /// `a[i]`
    INDEX_EXPR,
    /// `-a`, `!a`, `++a`
    PREFIX_EXPR,
    /// `a++`
    POSTFIX_EXPR,
    /// `a + b`, `a = b`, `a += b`
    BINARY_EXPR,
    /// `a ? b : c`
    TERNARY_EXPR,
    /// The text after an error, up to the end of the declaration.
    ERROR,
}

impl ShaderKind {
    pub fn is_trivia(self) -> bool {
        self <= ShaderKind::BYTE_ORDER_MARK
    }

    pub fn is_token(self) -> bool {
        self < ShaderKind::SHADER
    }

    pub fn from_raw(raw: u16) -> Option<ShaderKind> {
        ALL.get(raw as usize).copied()
    }
}

impl From<ShaderKind> for rowan::SyntaxKind {
    fn from(kind: ShaderKind) -> Self {
        rowan::SyntaxKind(kind as u16)
    }
}

/// The rowan language tag for shader trees.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shader {}

impl rowan::Language for Shader {
    type Kind = ShaderKind;

    fn kind_from_raw(raw: rowan::SyntaxKind) -> ShaderKind {
        ShaderKind::from_raw(raw.0).expect("a tree only holds kinds gdsyntax created")
    }

    fn kind_to_raw(kind: ShaderKind) -> rowan::SyntaxKind {
        kind.into()
    }
}

/// A node of a lossless shader tree.
pub type SyntaxNode = rowan::SyntaxNode<Shader>;
/// A token of a lossless shader tree.
pub type SyntaxToken = rowan::SyntaxToken<Shader>;

/// A parsed shader.
pub struct ShaderTree {
    source: String,
    root: SyntaxNode,
    error: Option<(usize, usize, String)>,
    lines: LineIndex,
}

/// Parse a shader (`.gdshader`), which starts with `shader_type`.
pub fn parse(source: impl Into<String>) -> ShaderTree {
    build(source.into(), false)
}

/// Parse a shader include (`.gdshaderinc`): declarations without
/// `shader_type`.
pub fn parse_include(source: impl Into<String>) -> ShaderTree {
    build(source.into(), true)
}

fn build(source: String, include: bool) -> ShaderTree {
    let parsed = parser::parse(&source, include);
    ShaderTree {
        root: SyntaxNode::new_root(parsed.green),
        error: parsed.error,
        lines: LineIndex::new(&source),
        source,
    }
}

line_methods!(ShaderTree);

impl ShaderTree {
    /// The root `SHADER` node.
    pub fn root(&self) -> &SyntaxNode {
        &self.root
    }

    /// The root as a typed [`ShaderFile`].
    pub fn file(&self) -> ShaderFile {
        ShaderFile::cast(self.root.clone()).expect("the root is always a SHADER")
    }

    /// The name after `shader_type`.
    pub fn shader_type(&self) -> Option<String> {
        self.file().shader_type()
    }

    pub fn has_errors(&self) -> bool {
        self.error.is_some()
    }

    /// Godot's error, if the shader has one: Godot stops at the first.
    pub fn errors(&self) -> Vec<SyntaxError> {
        self.error
            .iter()
            .map(|(start, end, message)| self.syntax_error(*start, *end, message))
            .collect()
    }
}

#[cfg(test)]
mod tests;
