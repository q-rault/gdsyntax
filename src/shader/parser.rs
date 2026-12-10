//! The shader parser: Godot's `_parse_shader`, `_parse_block` and
//! `_parse_expression`, without the checks that need types or names, built
//! into a lossless tree.
//!
//! Godot reads tokens one at a time, sometimes reads one and goes back, and
//! reports an error at the line of the last token it read. The parser keeps
//! the same reads: `pos` is the next token to put in the tree, and `read`
//! is how far Godot has read (`pos` or `pos + 1`), which gives the line of
//! an error.

use rowan::{Checkpoint, GreenNode, GreenNodeBuilder};

use super::ShaderKind as K;
use super::lexer::{self, Tk, Token};

/// The shader types Godot knows, in the order its messages list them.
const SHADER_TYPES: [&str; 6] = [
    "spatial",
    "canvas_item",
    "particles",
    "sky",
    "fog",
    "texture_blit",
];

fn shader_type_list() -> String {
    SHADER_TYPES.map(|name| format!("'{name}'")).join(", ")
}

/// The functions Godot calls for each shader type, where `return` is not
/// allowed.
fn is_stage_function(shader_type: &str, name: &str) -> bool {
    match shader_type {
        "spatial" | "canvas_item" => matches!(name, "vertex" | "fragment" | "light"),
        "particles" => matches!(name, "start" | "process"),
        "sky" => name == "sky",
        "fog" => name == "fog",
        "texture_blit" => name == "blit",
        _ => false,
    }
}

/// Godot's render and stencil modes (`ShaderTypes`): shader type, whether
/// it is a stencil mode, name, options (`blend` + `mix` is `blend_mix`).
const MODES: &[(&str, bool, &str, &[&str])] = &[
    (
        "spatial",
        false,
        "blend",
        &["mix", "add", "sub", "mul", "premul_alpha"],
    ),
    (
        "spatial",
        false,
        "depth_draw",
        &["opaque", "always", "never"],
    ),
    ("spatial", false, "depth_prepass_alpha", &[]),
    (
        "spatial",
        false,
        "depth_test",
        &["default", "disabled", "inverted"],
    ),
    ("spatial", false, "sss_mode_skin", &[]),
    ("spatial", false, "cull", &["back", "front", "disabled"]),
    ("spatial", false, "unshaded", &[]),
    ("spatial", false, "wireframe", &[]),
    (
        "spatial",
        false,
        "diffuse",
        &["lambert", "lambert_wrap", "burley", "toon"],
    ),
    (
        "spatial",
        false,
        "specular",
        &["schlick_ggx", "toon", "disabled"],
    ),
    ("spatial", false, "skip_vertex_transform", &[]),
    ("spatial", false, "world_vertex_coords", &[]),
    ("spatial", false, "ensure_correct_normals", &[]),
    ("spatial", false, "shadows_disabled", &[]),
    ("spatial", false, "ambient_light_disabled", &[]),
    ("spatial", false, "shadow_to_opacity", &[]),
    ("spatial", false, "vertex_lighting", &[]),
    ("spatial", false, "particle_trails", &[]),
    ("spatial", false, "alpha_to_coverage", &[]),
    ("spatial", false, "alpha_to_coverage_and_one", &[]),
    ("spatial", false, "debug_shadow_splits", &[]),
    ("spatial", false, "fog_disabled", &[]),
    ("spatial", false, "specular_occlusion_disabled", &[]),
    ("spatial", true, "read", &[]),
    ("spatial", true, "write", &[]),
    ("spatial", true, "write_depth_fail", &[]),
    (
        "spatial",
        true,
        "compare",
        &[
            "always",
            "less",
            "equal",
            "less_or_equal",
            "greater",
            "not_equal",
            "greater_or_equal",
        ],
    ),
    ("canvas_item", false, "skip_vertex_transform", &[]),
    (
        "canvas_item",
        false,
        "blend",
        &["mix", "add", "sub", "mul", "premul_alpha", "disabled"],
    ),
    ("canvas_item", false, "unshaded", &[]),
    ("canvas_item", false, "light_only", &[]),
    ("canvas_item", false, "world_vertex_coords", &[]),
    ("particles", false, "collision_use_scale", &[]),
    ("particles", false, "disable_force", &[]),
    ("particles", false, "disable_velocity", &[]),
    ("particles", false, "keep_data", &[]),
    ("sky", false, "use_half_res_pass", &[]),
    ("sky", false, "use_quarter_res_pass", &[]),
    ("sky", false, "disable_fog", &[]),
    ("sky", false, "use_debanding", &[]),
    (
        "texture_blit",
        false,
        "blend",
        &["mix", "add", "sub", "mul", "disabled"],
    ),
];

pub(crate) struct Parsed {
    pub green: GreenNode,
    pub error: Option<(usize, usize, String)>,
}

pub(crate) fn parse(source: &str, include: bool) -> Parsed {
    let from = if source.starts_with('\u{feff}') { 3 } else { 0 };
    let stripped = lexer::strip(source, from);
    let tokens = lexer::tokenize(&stripped);
    let mut parser = Parser {
        source,
        tokens: &tokens,
        pos: 0,
        read: 0,
        cursor: 0,
        builder: GreenNodeBuilder::new(),
        error: None,
        structs: Vec::new(),
        shader_type: None,
        render_modes: Vec::new(),
        stencil_modes: Vec::new(),
        defined_modes: Vec::new(),
        stencil_reference: false,
        group_open: false,
        function: None,
    };
    parser.builder.start_node(K::SHADER.into());
    parser.shader(include);
    parser.trivia_to(source.len());
    parser.builder.finish_node();

    // What Godot's preprocessor reports comes first; with directives or
    // include markers, the code the parser would see is not this one.
    let has_markers = stripped
        .chars
        .windows(3)
        .any(|w| w[0] == '@' && w[1] == '@' && (w[2] == '>' || w[2] == '<'));
    let error = if let Some(line) = stripped.comment_error {
        let start = line_start(source, line);
        Some((start, start, "Block comment mismatch".to_string()))
    } else if stripped.has_directive || has_markers {
        None
    } else {
        parser.error
    };
    Parsed {
        green: parser.builder.finish(),
        error,
    }
}

fn line_start(source: &str, line: usize) -> usize {
    if line <= 1 {
        return 0;
    }
    source
        .match_indices('\n')
        .nth(line - 2)
        .map_or(source.len(), |(index, _)| index + 1)
}

/// The parse failed: Godot stopped. The error is in `Parser::error`.
struct Fail;
type R<T = ()> = Result<T, Fail>;

#[derive(Clone, Copy, PartialEq)]
enum Block {
    Normal,
    Switch,
    Case,
    Default,
    ForInit,
    ForCondition,
    ForExpression,
}

/// What a block allows, from the statements around it.
#[derive(Clone, Copy, Default)]
struct Flow {
    can_break: bool,
    can_continue: bool,
    in_case: bool,
}

impl Flow {
    fn looping(self) -> Flow {
        Flow {
            can_break: true,
            can_continue: true,
            ..self
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Ctx {
    /// The third part of a `for`: a `)` ends it, even empty.
    for_expression: bool,
    /// The middle of `a ? b : c`: a `:` ends it.
    ternary: bool,
}

struct Function {
    name: String,
    /// The return type's name, for messages; `None` for `void`.
    returns: Option<String>,
    return_array: bool,
    saw_return: bool,
}

struct Parser<'a> {
    source: &'a str,
    tokens: &'a [Token],
    pos: usize,
    read: usize,
    cursor: usize,
    builder: GreenNodeBuilder<'static>,
    error: Option<(usize, usize, String)>,
    /// Structs declared so far, with their member counts.
    structs: Vec<(String, usize)>,
    shader_type: Option<String>,
    render_modes: Vec<String>,
    stencil_modes: Vec<String>,
    /// Modes with options set so far: (stencil, name, mode).
    defined_modes: Vec<(bool, &'static str, String)>,
    stencil_reference: bool,
    group_open: bool,
    function: Option<Function>,
}

fn token_kind(tk: Tk) -> K {
    match tk {
        Tk::Identifier => K::IDENTIFIER,
        Tk::True | Tk::False => K::BOOLEAN,
        Tk::FloatConstant => K::FLOAT,
        Tk::IntConstant => K::INT,
        Tk::UintConstant => K::UINT,
        Tk::StringConstant => K::STRING,
        Tk::BracketOpen => K::L_BRACKET,
        Tk::BracketClose => K::R_BRACKET,
        Tk::CurlyBracketOpen => K::L_BRACE,
        Tk::CurlyBracketClose => K::R_BRACE,
        Tk::ParenthesisOpen => K::L_PAREN,
        Tk::ParenthesisClose => K::R_PAREN,
        Tk::Question => K::QUESTION,
        Tk::Comma => K::COMMA,
        Tk::Colon => K::COLON,
        Tk::Semicolon => K::SEMICOLON,
        Tk::Period => K::PERIOD,
        Tk::Error | Tk::Eof | Tk::Cursor | Tk::Empty => K::ERROR_TOKEN,
        tk if tk.is_datatype() => K::TYPE_KW,
        tk if tk.is_precision() => K::PRECISION_KW,
        tk if tk.is_interpolation() => K::INTERPOLATION_KW,
        tk if tk.is_hint() => K::HINT_KW,
        tk if (Tk::OpEqual..=Tk::OpDecrement).contains(&tk) => K::OPERATOR,
        _ => K::KEYWORD,
    }
}

/// Godot's priority of a binary operator; lower binds tighter.
fn priority(tk: Tk) -> Option<u8> {
    Some(match tk {
        Tk::OpMul | Tk::OpDiv | Tk::OpMod => 4,
        Tk::OpAdd | Tk::OpSub => 5,
        Tk::OpShiftLeft | Tk::OpShiftRight => 6,
        Tk::OpLess | Tk::OpLessEqual | Tk::OpGreater | Tk::OpGreaterEqual => 7,
        Tk::OpEqual | Tk::OpNotEqual => 8,
        Tk::OpBitAnd => 9,
        Tk::OpBitXor => 10,
        Tk::OpBitOr => 11,
        Tk::OpAnd => 12,
        Tk::OpOr => 14,
        Tk::Question | Tk::Colon => 15,
        tk if tk.is_assign() => 16,
        _ => return None,
    })
}

impl<'a> Parser<'a> {
    // ---- Tokens and errors ----

    fn tok(&self, index: usize) -> &'a Token {
        &self.tokens[index.min(self.tokens.len() - 1)]
    }

    fn kind(&self) -> Tk {
        self.tok(self.pos).tk
    }

    /// Godot's `_get_token`: read the next token without putting it in the
    /// tree yet. A token the lexer rejected fails here.
    fn get(&mut self) -> R<Tk> {
        self.read = self.pos + 1;
        let token = self.tok(self.pos);
        if token.tk == Tk::Error {
            return Err(self.fail(&token.text.clone()));
        }
        Ok(token.tk)
    }

    /// `_get_token` then `_set_tkpos` back: what comes next.
    fn look(&mut self) -> R<Tk> {
        let tk = self.get()?;
        self.read = self.pos;
        Ok(tk)
    }

    /// Godot's `_lookup_next`, which debug builds of Godot call to complete
    /// keywords: the two tokens after the last one read are tokenized, so
    /// an error in them comes first.
    fn lookahead(&mut self) -> R {
        for index in [self.read, self.read + 1] {
            let token = self.tok(index);
            if token.tk == Tk::Error {
                self.read = index + 1;
                return Err(self.fail(&token.text.clone()));
            }
        }
        Ok(())
    }

    /// Godot's `_set_error`: the first error wins, at the last token read.
    fn fail(&mut self, message: &str) -> Fail {
        if self.error.is_none() {
            let (start, end) = match self.read.checked_sub(1) {
                Some(index) => {
                    let token = self.tok(index);
                    (token.start, token.end)
                }
                None => (0, 0),
            };
            self.error = Some((start, end, message.to_string()));
        }
        Fail
    }

    fn fail_expected(&mut self, what: &str) -> Fail {
        self.fail(&format!("Expected a '{what}'."))
    }

    fn fail_expected2(&mut self, first: &str, second: &str) -> Fail {
        self.fail(&format!("Expected a '{first}' or '{second}'."))
    }

    fn fail_expected_after(&mut self, what: &str, after: &str) -> Fail {
        self.fail(&format!("Expected a '{what}' after '{after}'."))
    }

    /// Read a token that must be `tk`, and put it in the tree.
    fn expect(&mut self, tk: Tk, message: impl FnOnce(&mut Self) -> Fail) -> R {
        if self.get()? != tk {
            return Err(message(self));
        }
        self.bump();
        Ok(())
    }

    // ---- Tree ----

    fn trivia_to(&mut self, end: usize) {
        while self.cursor < end {
            let rest = &self.source[self.cursor..end];
            let c = rest.chars().next().unwrap();
            let length = if c == '\u{feff}' {
                self.trivia(K::BYTE_ORDER_MARK, 3);
                continue;
            } else if c == '\n' {
                self.trivia(K::LINE_BREAK, 1);
                continue;
            } else if rest.starts_with("//") {
                (K::COMMENT, rest.find('\n').unwrap_or(rest.len()))
            } else if let Some(body) = rest.strip_prefix("/*") {
                (
                    K::BLOCK_COMMENT,
                    body.find("*/").map_or(rest.len(), |i| i + 4),
                )
            } else if c == '#' {
                let mut length = rest.len();
                let mut search = 0;
                while let Some(i) = rest[search..].find('\n') {
                    let line_end = search + i;
                    if rest[..line_end]
                        .trim_end_matches(['\r', ' ', '\t'])
                        .ends_with('\\')
                    {
                        search = line_end + 1;
                    } else {
                        length = line_end;
                        break;
                    }
                }
                (K::DIRECTIVE, length)
            } else if c.is_whitespace() || (c as u32) < 32 {
                let length = rest
                    .find(|c: char| c == '\n' || !(c.is_whitespace() || (c as u32) < 32))
                    .unwrap_or(rest.len());
                (K::WHITESPACE, length)
            } else {
                (K::ERROR_TOKEN, c.len_utf8())
            };
            self.trivia(length.0, length.1.max(1));
        }
    }

    fn trivia(&mut self, kind: K, length: usize) {
        let end = (self.cursor + length).min(self.source.len());
        self.builder
            .token(kind.into(), &self.source[self.cursor..end]);
        self.cursor = end;
    }

    /// Put the next token in the tree.
    fn bump(&mut self) {
        let token = self.tok(self.pos);
        if token.tk == Tk::Eof {
            return;
        }
        self.trivia_to(token.start);
        self.builder.token(
            token_kind(token.tk).into(),
            &self.source[token.start..token.end],
        );
        self.cursor = token.end;
        self.pos += 1;
        self.read = self.pos;
    }

    fn checkpoint(&mut self) -> Checkpoint {
        // Trivia before a node stays outside it.
        let start = self.tok(self.pos).start;
        self.trivia_to(start);
        self.builder.checkpoint()
    }

    fn node<T>(&mut self, kind: K, body: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        let start = self.tok(self.pos).start;
        self.trivia_to(start);
        self.builder.start_node(kind.into());
        let result = body(self);
        self.builder.finish_node();
        result
    }

    fn node_at<T>(
        &mut self,
        at: Checkpoint,
        kind: K,
        body: impl FnOnce(&mut Self) -> R<T>,
    ) -> R<T> {
        self.builder.start_node_at(at, kind.into());
        let result = body(self);
        self.builder.finish_node();
        result
    }

    // ---- The shader ----

    fn shader(&mut self, include: bool) {
        if !include && self.header().is_err() {
            self.recover(0);
        }
        loop {
            let start = self.pos;
            match self.get() {
                Ok(Tk::Eof) => break,
                Ok(_) => {}
                Err(Fail) => {
                    self.recover(start);
                    continue;
                }
            }
            if self.declaration().is_err() {
                self.recover(start);
            }
        }
    }

    /// After an error, put the rest of the declaration in an `ERROR` node:
    /// up to a `;` or a `}` closing the braces it opened.
    fn recover(&mut self, start: usize) {
        let mut depth = 0usize;
        for token in &self.tokens[start..self.pos] {
            match token.tk {
                Tk::CurlyBracketOpen => depth += 1,
                Tk::CurlyBracketClose => depth = depth.saturating_sub(1),
                _ => {}
            }
        }
        if self.kind() == Tk::Eof {
            return;
        }
        let checkpoint = self.checkpoint();
        self.builder.start_node_at(checkpoint, K::ERROR.into());
        loop {
            let tk = self.kind();
            if tk == Tk::Eof {
                break;
            }
            self.bump();
            match tk {
                Tk::CurlyBracketOpen => depth += 1,
                Tk::CurlyBracketClose => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        break;
                    }
                }
                Tk::Semicolon if depth == 0 => break,
                _ => {}
            }
        }
        self.builder.finish_node();
    }

    fn header(&mut self) -> R {
        self.node(K::SHADER_TYPE_DECL, |p| {
            if p.get()? != Tk::ShaderType {
                return Err(p.fail(&format!(
                    "Expected 'shader_type' at the beginning of shader. Valid types are: {}.",
                    shader_type_list()
                )));
            }
            p.bump();
            let Some(name) = p.identifier()? else {
                return Err(p.fail(&format!(
                    "Expected an identifier after 'shader_type', indicating the type of shader. Valid types are: {}.",
                    shader_type_list()
                )));
            };
            if !SHADER_TYPES.contains(&name.as_str()) {
                return Err(p.fail(&format!(
                    "Invalid shader type. Valid types are: {}",
                    shader_type_list()
                )));
            }
            p.shader_type = Some(name.clone());
            if p.look()? != Tk::Semicolon {
                return Err(p.fail_expected_after(";", &format!("shader_type {name}")));
            }
            p.get()?;
            p.bump();
            Ok(())
        })
    }

    /// `_get_completable_identifier`: an identifier, then a look at the
    /// token after it. When the token is not an identifier, Godot has read
    /// it.
    fn identifier(&mut self) -> R<Option<String>> {
        if self.get()? != Tk::Identifier {
            return Ok(None);
        }
        let name = self.tok(self.pos).text.clone();
        self.bump();
        self.look()?;
        Ok(Some(name))
    }

    fn declaration(&mut self) -> R {
        match self.kind() {
            Tk::RenderMode => self.node(K::RENDER_MODE_DECL, |p| p.modes(false)),
            Tk::StencilMode => self.node(K::STENCIL_MODE_DECL, |p| p.modes(true)),
            Tk::Struct => self.node(K::STRUCT_DECL, Self::struct_decl),
            Tk::Global | Tk::Instance | Tk::Uniform => self.node(K::UNIFORM_DECL, Self::uniform),
            Tk::Varying => self.node(K::VARYING_DECL, Self::varying),
            Tk::UniformGroup => self.node(K::GROUP_UNIFORMS_DECL, Self::group_uniforms),
            Tk::ShaderType => Err(self.fail("Shader type is already defined.")),
            _ => self.global(),
        }
    }

    fn modes(&mut self, stencil: bool) -> R {
        self.bump();
        loop {
            if stencil && self.get()?.is_integer_constant() {
                let value = self.tok(self.pos).value;
                self.bump();
                let shown = value as i64;
                if self.stencil_reference {
                    return Err(self.fail(&format!(
                        "Duplicated stencil mode reference value: '{shown}'."
                    )));
                }
                if value > 255.0 {
                    return Err(self.fail(&format!(
                        "Stencil mode reference value cannot be greater than 255: '{shown}'."
                    )));
                }
                self.stencil_reference = true;
            } else {
                self.read = self.pos;
                let what = if stencil { "stencil" } else { "render" };
                let Some(mode) = self.identifier()? else {
                    return Err(self.fail(&format!("Expected an identifier for {what} mode.")));
                };
                let modes = if stencil {
                    &self.stencil_modes
                } else {
                    &self.render_modes
                };
                if modes.contains(&mode) {
                    return Err(self.fail(&format!("Duplicated {what} mode: '{mode}'.")));
                }
                self.check_mode(stencil, &mode)?;
                if stencil {
                    self.stencil_modes.push(mode);
                } else {
                    self.render_modes.push(mode);
                }
            }
            match self.get()? {
                Tk::Comma => self.bump(),
                Tk::Semicolon => {
                    self.bump();
                    return Ok(());
                }
                _ => {
                    let text = self.tok(self.pos).godot_text();
                    return Err(self.fail(&format!("Unexpected token: '{text}'.")));
                }
            }
        }
    }

    /// The end of `_parse_shader_mode`: the mode must be one of the
    /// shader type's, or of any type's in an include.
    fn check_mode(&mut self, stencil: bool, mode: &str) -> R {
        let what = if stencil { "stencil" } else { "render" };
        let mut found = false;
        for shader_type in SHADER_TYPES {
            if self
                .shader_type
                .as_deref()
                .is_some_and(|own| own != shader_type)
            {
                continue;
            }
            let modes = MODES
                .iter()
                .filter(|(owner, kind, _, _)| *owner == shader_type && *kind == stencil);
            for &(_, _, name, options) in modes {
                if !mode.starts_with(name) {
                    continue;
                }
                if options.is_empty() {
                    found = true;
                    break;
                }
                // Godot skips the character after the name, whatever it is.
                let option = mode.get(name.len() + 1..).unwrap_or("");
                if options.contains(&option) {
                    found = true;
                    let defined = self
                        .defined_modes
                        .iter()
                        .find(|(kind, other, _)| *kind == stencil && *other == name);
                    if let Some((_, _, before)) = defined {
                        let message = format!(
                            "Redefinition of {what} mode: '{mode}'. The '{name}' mode has already been set to '{before}'."
                        );
                        return Err(self.fail(&message));
                    }
                    self.defined_modes.push((stencil, name, mode.to_string()));
                    break;
                }
            }
        }
        if !found {
            return Err(self.fail(&format!("Invalid {what} mode: '{mode}'.")));
        }
        Ok(())
    }

    fn is_struct(&self, index: usize) -> bool {
        let token = self.tok(index);
        token.tk == Tk::Identifier && self.structs.iter().any(|(name, _)| *name == token.text)
    }

    fn struct_members(&self, index: usize) -> Option<usize> {
        let token = self.tok(index);
        if token.tk != Tk::Identifier {
            return None;
        }
        self.structs
            .iter()
            .find(|(name, _)| *name == token.text)
            .map(|&(_, members)| members)
    }

    /// The name of the type token at `pos`, for messages.
    fn type_name(&self) -> String {
        let token = self.tok(self.pos);
        self.source[token.start..token.end].to_string()
    }

    fn check_precision(&mut self, precision: bool, struct_type: bool, tk: Tk) -> R {
        if precision && struct_type {
            return Err(self.fail("The precision modifier cannot be used on structs."));
        }
        if precision && tk.is_boolean_type() {
            return Err(self.fail("The precision modifier cannot be used on boolean types."));
        }
        Ok(())
    }

    fn struct_decl(&mut self) -> R {
        self.bump();
        if self.get()? != Tk::Identifier {
            return Err(self.fail("Expected a struct identifier."));
        }
        let name = self.tok(self.pos).text.clone();
        self.bump();
        if self.structs.iter().any(|(other, _)| *other == name) {
            return Err(self.fail(&format!("Redefinition of '{name}'.")));
        }
        self.expect(Tk::CurlyBracketOpen, |p| p.fail_expected("{"))?;
        let mut members = 0;
        loop {
            let mut tk = self.get()?;
            if tk == Tk::CurlyBracketClose {
                self.bump();
                break;
            }
            self.node(K::MEMBER_DECL, |p| {
                if tk == Tk::Struct {
                    return Err(p.fail("Nested structs are not allowed."));
                }
                let precision = tk.is_precision();
                if precision {
                    p.bump();
                    tk = p.get()?;
                }
                let struct_type = p.is_struct(p.pos);
                if !tk.is_datatype() && !struct_type {
                    return Err(p.fail("Expected data type."));
                }
                p.check_precision(precision, struct_type, tk)?;
                if tk == Tk::TypeVoid || tk.is_sampler() {
                    let name = p.type_name();
                    return Err(p.fail(&format!("A '{name}' data type is not allowed here.")));
                }
                p.bump();
                let mut first = true;
                loop {
                    let mut tk = p.get()?;
                    if first {
                        first = false;
                        if tk != Tk::Identifier && tk != Tk::BracketOpen {
                            return Err(p.fail("Expected an identifier or '['."));
                        }
                        if tk == Tk::BracketOpen {
                            p.array_size(true)?;
                            tk = p.get()?;
                        }
                    }
                    if tk != Tk::Identifier {
                        return Err(p.fail("Expected an identifier."));
                    }
                    p.bump();
                    tk = p.get()?;
                    if tk == Tk::BracketOpen {
                        p.array_size(true)?;
                        tk = p.get()?;
                    }
                    if tk != Tk::Semicolon && tk != Tk::Comma {
                        return Err(p.fail_expected2(",", ";"));
                    }
                    p.bump();
                    members += 1;
                    if tk == Tk::Semicolon {
                        return Ok(());
                    }
                }
            })?;
        }
        if members == 0 {
            return Err(self.fail("Empty structs are not allowed."));
        }
        self.structs.push((name, members));
        self.expect(Tk::Semicolon, |p| p.fail_expected(";"))
    }

    /// `[size]`, `[]`: `_parse_array_size`, the `[` read but not in the tree.
    fn array_size(&mut self, forbid_unknown: bool) -> R<bool> {
        self.node(K::ARRAY_SIZE, |p| {
            p.bump();
            if p.get()? == Tk::BracketClose {
                if forbid_unknown {
                    return Err(p.fail("Unknown array size is forbidden in that context."));
                }
                p.bump();
                return Ok(true);
            }
            p.read = p.pos;
            let start = p.pos;
            let empty = p.expression(Ctx::default())?;
            // Godot needs a constant: a literal is checked here, a named
            // constant is not.
            let size = &p.tokens[start..p.pos];
            let invalid = match size {
                [number] => {
                    number.tk == Tk::FloatConstant
                        || (number.tk.is_integer_constant() && number.value <= 0.0)
                }
                [sign, number] => {
                    sign.tk == Tk::OpSub && matches!(number.tk, Tk::IntConstant | Tk::FloatConstant)
                }
                _ => false,
            };
            if empty || invalid {
                return Err(p.fail("Expected a positive integer constant."));
            }
            p.expect(Tk::BracketClose, |p| p.fail_expected("]"))?;
            Ok(false)
        })
    }

    fn uniform(&mut self) -> R {
        let scope = self.kind();
        if scope != Tk::Uniform {
            self.lookahead()?;
            self.bump();
            if self.get()? != Tk::Uniform {
                let after = if scope == Tk::Global {
                    "global"
                } else {
                    "instance"
                };
                return Err(self.fail_expected_after("uniform", after));
            }
        }
        self.bump();
        let mut tk = self.get()?;
        self.lookahead()?;
        if tk.is_interpolation() {
            self.bump();
            return Err(self.fail("Interpolation qualifiers are not supported for uniforms."));
        }
        let precision = tk.is_precision();
        if precision {
            self.bump();
            tk = self.get()?;
            self.lookahead()?;
        }
        if self.is_struct(self.pos) {
            return Err(self.fail("The 'struct' data type is not supported for uniforms."));
        }
        if !tk.is_datatype() {
            return Err(self.fail("Expected data type."));
        }
        self.check_precision(precision, false, tk)?;
        if tk == Tk::TypeVoid {
            return Err(self.fail("The 'void' data type is not allowed here."));
        }
        self.bump();
        let mut array = self.variable_name()?;
        tk = self.get()?;
        if tk == Tk::BracketOpen {
            self.array_size(true)?;
            array = true;
            tk = self.get()?;
        }
        if tk == Tk::Colon {
            self.bump();
            loop {
                self.node(K::HINT, |p| p.hint(array))?;
                if self.get()? != Tk::Comma {
                    break;
                }
                self.bump();
            }
            tk = self.get()?;
        }
        if tk == Tk::OpAssign {
            self.bump();
            if array {
                return Err(self.fail("Setting default values to uniform arrays is not supported."));
            }
            if self.expression(Ctx::default())? {
                return Err(self.fail("Expected constant expression after '='."));
            }
            tk = self.get()?;
        }
        if tk != Tk::Semicolon {
            return Err(self.fail_expected(";"));
        }
        self.bump();
        Ok(())
    }

    /// `name` or `[size] name` after a uniform's or a varying's type.
    /// Whether the variable is an array.
    fn variable_name(&mut self) -> R<bool> {
        let mut tk = self.get()?;
        if tk != Tk::Identifier && tk != Tk::BracketOpen {
            return Err(self.fail("Expected an identifier or '['."));
        }
        let mut array = false;
        if tk == Tk::BracketOpen {
            self.array_size(true)?;
            array = true;
            tk = self.get()?;
        }
        if tk != Tk::Identifier {
            return Err(self.fail("Expected an identifier."));
        }
        self.bump();
        Ok(array)
    }

    fn hint(&mut self, array: bool) -> R {
        let tk = self.get()?;
        if !tk.is_hint() {
            return Err(self.fail("Expected valid type hint after ':'."));
        }
        if array
            && !matches!(
                tk,
                Tk::HintSourceColor
                    | Tk::HintColorConversionDisabled
                    | Tk::HintDefaultBlackTexture
                    | Tk::HintDefaultWhiteTexture
                    | Tk::HintDefaultTransparentTexture
                    | Tk::HintNormalTexture
                    | Tk::HintRoughnessNormalTexture
                    | Tk::HintRoughnessR
                    | Tk::HintRoughnessG
                    | Tk::HintRoughnessB
                    | Tk::HintRoughnessA
                    | Tk::HintRoughnessGray
                    | Tk::HintAnisotropyTexture
                    | Tk::FilterNearest
                    | Tk::FilterLinear
                    | Tk::FilterNearestMipmap
                    | Tk::FilterLinearMipmap
                    | Tk::FilterNearestMipmapAnisotropic
                    | Tk::FilterLinearMipmapAnisotropic
                    | Tk::RepeatEnable
                    | Tk::RepeatDisable
                    | Tk::HintNoStorage
                    | Tk::HintNoEditor
            )
        {
            return Err(self.fail("This hint is not supported for uniform arrays."));
        }
        self.bump();
        match tk {
            Tk::HintRange => {
                self.expect(Tk::ParenthesisOpen, |p| {
                    p.fail_expected_after("(", "hint_range")
                })?;
                if self.expression(Ctx::default())? {
                    return Err(self.fail("Expected a valid numeric expression."));
                }
                self.expect(Tk::Comma, |p| p.fail_expected(","))?;
                if self.expression(Ctx::default())? {
                    return Err(self.fail("Expected a valid numeric expression after ','."));
                }
                if self.get()? == Tk::Comma {
                    self.bump();
                    if self.expression(Ctx::default())? {
                        return Err(self.fail("Expected a valid numeric expression after ','."));
                    }
                    self.get()?;
                }
                if self.kind() != Tk::ParenthesisClose {
                    return Err(self.fail_expected(")"));
                }
                self.bump();
            }
            Tk::HintEnum => {
                self.expect(Tk::ParenthesisOpen, |p| {
                    p.fail_expected_after("(", "hint_enum")
                })?;
                loop {
                    self.expect(Tk::StringConstant, |p| {
                        p.fail("Expected a string constant.")
                    })?;
                    match self.get()? {
                        Tk::ParenthesisClose => {
                            self.bump();
                            break;
                        }
                        Tk::Comma => self.bump(),
                        _ => return Err(self.fail("Expected ',' or ')' after string constant.")),
                    }
                }
            }
            Tk::HintInstanceIndex => {
                self.expect(Tk::ParenthesisOpen, |p| {
                    p.fail_expected_after("(", "instance_index")
                })?;
                let tk = self.get()?;
                if tk == Tk::OpSub {
                    return Err(self.fail("The instance index can't be negative."));
                }
                if !tk.is_integer_constant() {
                    return Err(self.fail("Expected an integer constant."));
                }
                let value = self.tok(self.pos).value;
                self.bump();
                if value > 15.0 {
                    return Err(
                        self.fail("Allowed instance uniform indices must be within [0..15] range.")
                    );
                }
                self.expect(Tk::ParenthesisClose, |p| p.fail_expected(")"))?;
            }
            _ => {}
        }
        Ok(())
    }

    fn varying(&mut self) -> R {
        self.bump();
        let mut tk = self.get()?;
        self.lookahead()?;
        if tk.is_interpolation() {
            self.bump();
            tk = self.get()?;
            self.lookahead()?;
        }
        let precision = tk.is_precision();
        if precision {
            self.bump();
            tk = self.get()?;
            self.lookahead()?;
        }
        if self.is_struct(self.pos) {
            return Err(self.fail("The 'struct' data type is not allowed here."));
        }
        if !tk.is_datatype() {
            return Err(self.fail("Expected data type."));
        }
        self.check_precision(precision, false, tk)?;
        if tk == Tk::TypeVoid {
            return Err(self.fail("The 'void' data type is not allowed here."));
        }
        if tk.is_sampler() {
            return Err(self.fail("Invalid data type for varying."));
        }
        self.bump();
        let array = self.variable_name()?;
        tk = self.get()?;
        if tk != Tk::Semicolon && tk != Tk::BracketOpen {
            return Err(if array {
                self.fail_expected(";")
            } else {
                self.fail_expected2(";", "[")
            });
        }
        if tk == Tk::BracketOpen {
            self.array_size(true)?;
            // Godot reads the token after `]` without checking it.
            self.get()?;
        }
        self.bump();
        Ok(())
    }

    fn group_uniforms(&mut self) -> R {
        self.bump();
        let mut tk = self.get()?;
        if tk == Tk::Identifier {
            self.bump();
            self.group_open = true;
            tk = self.get()?;
            while tk == Tk::Period {
                self.bump();
                if self.get()? != Tk::Identifier {
                    return Err(self.fail("Expected an uniform subgroup identifier."));
                }
                self.bump();
                tk = self.get()?;
            }
            if tk != Tk::Semicolon {
                return Err(self.fail_expected2(";", "."));
            }
        } else if tk != Tk::Semicolon {
            return Err(self.fail(if self.group_open {
                "Expected an uniform group identifier or `;`."
            } else {
                "Expected an uniform group identifier."
            }));
        } else if !self.group_open {
            return Err(self.fail("Group needs to be opened before."));
        } else {
            self.group_open = false;
        }
        self.bump();
        Ok(())
    }

    /// A constant or a function: Godot's `default:` case.
    fn global(&mut self) -> R {
        let checkpoint = self.checkpoint();
        let start = self.pos;
        let mut tk = self.kind();
        let constant = tk == Tk::Const;
        if constant {
            self.bump();
            tk = self.get()?;
        }
        let precision = tk.is_precision();
        if precision {
            self.bump();
            tk = self.get()?;
        }
        let struct_type = self.is_struct(self.pos);
        if !struct_type {
            self.lookahead()?;
            if !tk.is_datatype() {
                // Nothing of a declaration: Godot's message for whatever
                // token is here.
                let message = "Expected constant, function, uniform or varying.";
                if self.pos == start {
                    return Err(self.fail(message));
                }
                return self.node_at(checkpoint, K::CONST_DECL, |p| Err(p.fail(message)));
            }
            if tk.is_sampler() {
                return Err(self.fail(if constant {
                    "Invalid constant type (samplers are not allowed)."
                } else {
                    "Invalid function type (samplers are not allowed)."
                }));
            }
        }
        self.check_precision(precision, struct_type, tk)?;
        let void = tk == Tk::TypeVoid;
        let returns = (!void).then(|| self.type_name());
        self.bump();
        // `type[size] name`, then the name.
        let mut array = false;
        let mut unknown = false;
        if self.look()? == Tk::BracketOpen {
            self.get()?;
            unknown = self.array_size(!constant)?;
            array = true;
        }
        self.read = self.pos;
        let name_checkpoint = self.checkpoint();
        let Some(name) = self.identifier()? else {
            let message = if constant {
                "Expected an identifier or '[' after type."
            } else {
                "Expected a function name after type."
            };
            return self.node_at(checkpoint, K::CONST_DECL, |p| Err(p.fail(message)));
        };
        if self.structs.iter().any(|(other, _)| *other == name) {
            return self.node_at(checkpoint, K::CONST_DECL, |p| {
                Err(p.fail(&format!("Redefinition of '{name}'.")))
            });
        }
        if self.get()? != Tk::ParenthesisOpen {
            if void {
                return self.node_at(checkpoint, K::FUNCTION_DECL, |p| {
                    Err(p.fail("Expected '(' after function identifier."))
                });
            }
            return self.node_at(checkpoint, K::CONST_DECL, |p| {
                p.constant(name_checkpoint, constant, array, unknown)
            });
        }
        if constant {
            return self.node_at(checkpoint, K::FUNCTION_DECL, |p| {
                Err(p.fail("'const' qualifier cannot be used with a function return type."))
            });
        }
        self.node_at(checkpoint, K::FUNCTION_DECL, |p| {
            p.function(name, returns, array)
        })
    }

    /// A global constant, after its first name; the next token is read.
    fn constant(
        &mut self,
        name: Checkpoint,
        constant: bool,
        fixed_array: bool,
        mut unknown: bool,
    ) -> R {
        let mut first = true;
        loop {
            let declarator = |p: &mut Self| -> R<Tk> {
                if !first {
                    // The name, read by the caller.
                    p.bump();
                    p.get()?;
                }
                let mut array = fixed_array;
                let mut tk = p.kind();
                if tk == Tk::BracketOpen {
                    unknown = p.array_size(false)? || unknown;
                    array = true;
                    tk = p.get()?;
                }
                if tk == Tk::OpAssign {
                    if !constant {
                        return Err(p.fail(
                            "Global non-constant variables are not supported. Expected 'const' keyword before constant definition.",
                        ));
                    }
                    p.bump();
                    if array || unknown {
                        p.array_initializer(unknown, false)?;
                    } else if p.expression(Ctx::default())? {
                        return Err(p.empty_value());
                    }
                    tk = p.get()?;
                } else if array || unknown {
                    return Err(p.fail("Expected array initialization."));
                } else {
                    return Err(p.fail("Expected initialization of constant."));
                }
                Ok(tk)
            };
            let tk = if first {
                self.node_at(name, K::DECLARATOR, declarator)?
            } else {
                self.node(K::DECLARATOR, declarator)?
            };
            first = false;
            unknown = false;
            match tk {
                Tk::Comma => {
                    self.bump();
                    if self.get()? != Tk::Identifier {
                        return Err(self.fail("Expected an identifier after type."));
                    }
                }
                Tk::Semicolon => {
                    self.bump();
                    return Ok(());
                }
                _ => return Err(self.fail_expected2(",", ";")),
            }
        }
    }

    /// The value of an array declaration, after `=`: `{a, b}`,
    /// `float[2](a, b)`, or (in a function) a call returning an array.
    fn array_initializer(&mut self, unknown: bool, local: bool) -> R {
        let mut tk = self.get()?;
        if local && tk == Tk::Identifier {
            self.read = self.pos;
            if self.expression(Ctx::default())? {
                return Err(self.fail("Expected array initializer."));
            }
            return Ok(());
        }
        let kind = if tk == Tk::CurlyBracketOpen {
            K::INITIALIZER_LIST
        } else {
            K::ARRAY_CONSTRUCTOR
        };
        self.node(kind, |p| {
            let mut full = false;
            if tk != Tk::CurlyBracketOpen {
                if unknown {
                    return Err(p.fail_expected("{"));
                }
                full = true;
                if tk.is_precision() {
                    p.bump();
                    tk = p.get()?;
                    if !tk.is_nonvoid_datatype() {
                        return Err(p.fail("Expected data type after precision modifier."));
                    }
                }
                if !p.is_struct(p.pos) && !tk.is_variable_datatype() {
                    return Err(p.fail("Invalid data type for the array."));
                }
                p.bump();
                if p.get()? != Tk::BracketOpen {
                    return Err(p.fail_expected("["));
                }
                p.array_size(false)?;
                tk = p.get()?;
            }
            let curly = tk == Tk::CurlyBracketOpen;
            if unknown && !curly {
                return Err(p.fail_expected("{"));
            }
            if full && curly {
                return Err(p.fail_expected("("));
            }
            if tk != Tk::ParenthesisOpen && !curly {
                return Err(p.fail_expected("("));
            }
            p.node(K::ARG_LIST, |p| {
                p.bump();
                p.elements(curly)
            })
        })
    }

    /// `a, b)` or `a, b}`: the elements of an array.
    fn elements(&mut self, curly: bool) -> R {
        loop {
            if self.expression(Ctx::default())? {
                return Err(self.empty_value());
            }
            match self.get()? {
                Tk::Comma => self.bump(),
                Tk::ParenthesisClose if !curly => break,
                Tk::CurlyBracketClose if curly => break,
                _ => {
                    return Err(if curly {
                        self.fail_expected2("}", ",")
                    } else {
                        self.fail_expected2(")", ",")
                    });
                }
            }
        }
        self.bump();
        Ok(())
    }

    /// An empty expression where a value is needed: Godot fails on its
    /// type (`void`), here with a message of its own.
    fn empty_value(&mut self) -> Fail {
        let text = self.tok(self.pos).godot_text();
        self.fail(&format!("Expected expression, found: '{text}'."))
    }

    fn function(&mut self, name: String, returns: Option<String>, return_array: bool) -> R {
        self.node(K::PARAM_LIST, |p| {
            p.bump();
            let mut tk = p.get()?;
            while tk != Tk::ParenthesisClose {
                tk = p.node(K::PARAM, |p| p.parameter(tk))?;
            }
            p.bump();
            Ok(())
        })?;
        if self.get()? != Tk::CurlyBracketOpen {
            return Err(self.fail("Expected a '{' to begin function."));
        }
        self.function = Some(Function {
            name,
            returns,
            return_array,
            saw_return: false,
        });
        let result = self.node(K::BLOCK, |p| {
            p.bump();
            p.block(Block::Normal, false, Flow::default())
        });
        let function = self.function.take().unwrap();
        result?;
        if function.returns.is_some() && !function.saw_return {
            return Err(
                self.fail("Expected at least one 'return' statement in a non-void function.")
            );
        }
        Ok(())
    }

    /// A parameter, from `tk` (read). The token after it, read.
    fn parameter(&mut self, mut tk: Tk) -> R<Tk> {
        self.lookahead()?;
        let constant = tk == Tk::Const;
        if constant {
            self.bump();
            tk = self.get()?;
            self.lookahead()?;
        }
        let mut output = false;
        if tk.is_arg_qualifier() {
            if constant && tk != Tk::ArgIn {
                let what = if tk == Tk::ArgOut { "out" } else { "inout" };
                return Err(self.fail(&format!(
                    "The '{what}' qualifier cannot be used within a function parameter declared with 'const'."
                )));
            }
            output = tk != Tk::ArgIn;
            self.bump();
            tk = self.get()?;
            self.lookahead()?;
        }
        let precision = tk.is_precision();
        if precision {
            self.bump();
            tk = self.get()?;
            self.lookahead()?;
        }
        let struct_type = self.is_struct(self.pos);
        if !struct_type && !tk.is_datatype() {
            return Err(self.fail("Expected a valid data type for argument."));
        }
        if output && tk.is_sampler() {
            return Err(self.fail("Opaque types cannot be output parameters."));
        }
        if !struct_type && tk == Tk::TypeVoid {
            return Err(self.fail("Void type not allowed as argument."));
        }
        self.check_precision(precision, struct_type, tk)?;
        self.bump();
        tk = self.get()?;
        if tk == Tk::BracketOpen {
            self.array_size(true)?;
            tk = self.get()?;
        }
        if tk != Tk::Identifier {
            return Err(self.fail("Expected an identifier for argument name."));
        }
        self.bump();
        tk = self.get()?;
        if tk == Tk::BracketOpen {
            self.array_size(true)?;
            tk = self.get()?;
        }
        match tk {
            Tk::Comma => {
                self.bump();
                self.get()
            }
            Tk::ParenthesisClose => Ok(tk),
            _ => Err(self.fail_expected2(",", ")")),
        }
    }

    // ---- Statements ----

    /// Godot's `_parse_block`, the `{` in the tree. Puts the closing `}` in
    /// the tree; with `just_one`, parses one statement. `in_case`: this
    /// block or one around it is a `case` or `default`, where `break` and
    /// `return` end the block.
    fn block(&mut self, block: Block, just_one: bool, flow: Flow) -> R {
        loop {
            let tk = self.get()?;
            if block == Block::Switch
                && !matches!(tk, Tk::CfCase | Tk::CfDefault | Tk::CurlyBracketClose)
            {
                return Err(self.fail("A switch may only contain 'case' and 'default' blocks."));
            }
            if tk == Tk::CurlyBracketClose {
                if just_one {
                    return Err(self.fail_expected("}"));
                }
                self.bump();
                return Ok(());
            }
            if block == Block::Case && matches!(tk, Tk::CfCase | Tk::CfDefault) {
                // The next label ends this one's statements.
                self.read = self.pos;
                return Ok(());
            }
            let stop = self.statement(tk, block, flow)?;
            if stop || just_one {
                return Ok(());
            }
        }
    }

    /// One statement, from its first token (read). Whether it ends the
    /// block: a `break` or `return` in a `case`.
    fn statement(&mut self, tk: Tk, block: Block, flow: Flow) -> R<bool> {
        let struct_type = self.is_struct(self.pos);
        let inner = Flow {
            in_case: flow.in_case || matches!(block, Block::Case | Block::Default),
            ..flow
        };
        match tk {
            _ if tk == Tk::Const
                || tk.is_precision()
                || tk.is_nonvoid_datatype()
                || struct_type =>
            {
                self.node(K::VAR_DECL, |p| p.local(struct_type))?;
                if block == Block::ForCondition {
                    return Err(
                        self.fail("The middle expression is expected to have a boolean data type.")
                    );
                }
            }
            Tk::CurlyBracketOpen => self.node(K::BLOCK, |p| {
                p.bump();
                p.block(Block::Normal, false, inner)
            })?,
            Tk::CfIf => self.node(K::IF_STMT, |p| {
                p.bump();
                p.condition("if", true)?;
                p.block(Block::Normal, true, inner)?;
                if p.look()? == Tk::CfElse {
                    p.get()?;
                    p.bump();
                    p.block(Block::Normal, true, inner)?;
                }
                Ok(())
            })?,
            Tk::CfSwitch => self.node(K::SWITCH_STMT, |p| {
                p.bump();
                p.condition("switch", false)?;
                p.expect(Tk::CurlyBracketOpen, |p| {
                    p.fail_expected_after("{", "switch")
                })?;
                let tk = p.look()?;
                if !matches!(tk, Tk::CfCase | Tk::CfDefault) {
                    p.get()?;
                    return Err(p.fail_expected2("case", "default"));
                }
                let mut default = tk == Tk::CfDefault;
                let cases = Flow {
                    can_break: true,
                    can_continue: false,
                    in_case: inner.in_case,
                };
                loop {
                    p.block(Block::Switch, true, cases)?;
                    match p.get()? {
                        Tk::CfCase => p.read = p.pos,
                        Tk::CfDefault => {
                            if default {
                                return Err(p.fail("Default case must be defined only once."));
                            }
                            default = true;
                            p.read = p.pos;
                        }
                        _ => {
                            // Godot reads the token after the cases, whatever
                            // it is: the `}`, or past it when the last case
                            // took the `}`.
                            p.bump();
                            return Ok(());
                        }
                    }
                }
            })?,
            Tk::CfCase | Tk::CfDefault => {
                let what = if tk == Tk::CfCase { "case" } else { "default" };
                if block != Block::Switch {
                    return Err(
                        self.fail(&format!("'{what}' must be placed within a 'switch' block."))
                    );
                }
                let kind = if tk == Tk::CfCase {
                    K::CASE_CLAUSE
                } else {
                    K::DEFAULT_CLAUSE
                };
                self.node(kind, |p| {
                    p.bump();
                    if tk == Tk::CfCase {
                        let mut label = p.get()?;
                        if label == Tk::OpSub {
                            p.bump();
                            label = p.get()?;
                        }
                        if !label.is_integer_constant() && label != Tk::Identifier {
                            return Err(p.fail("Expected an integer constant."));
                        }
                        p.bump();
                    }
                    p.expect(Tk::Colon, |p| p.fail_expected(":"))?;
                    let body = if tk == Tk::CfCase {
                        Block::Case
                    } else {
                        Block::Default
                    };
                    p.block(body, false, flow)
                })?;
                // The `case` statement ends the switch block's one statement.
            }
            Tk::CfDo => self.node(K::DO_WHILE_STMT, |p| {
                p.bump();
                p.block(Block::Normal, true, inner.looping())?;
                p.expect(Tk::CfWhile, |p| p.fail_expected_after("while", "do"))?;
                p.condition("while", false)?;
                p.expect(Tk::Semicolon, |p| p.fail_expected(";"))
            })?,
            Tk::CfWhile => self.node(K::WHILE_STMT, |p| {
                p.bump();
                p.condition("while", false)?;
                p.block(Block::Normal, true, inner.looping())
            })?,
            Tk::CfFor => self.node(K::FOR_STMT, |p| {
                p.bump();
                p.expect(Tk::ParenthesisOpen, |p| p.fail_expected_after("(", "for"))?;
                let header = Flow {
                    can_break: false,
                    can_continue: false,
                    in_case: inner.in_case,
                };
                p.block(Block::ForInit, true, header)?;
                p.block(Block::ForCondition, true, header)?;
                p.block(Block::ForExpression, true, header)?;
                p.block(Block::Normal, true, inner.looping())
            })?,
            Tk::CfReturn => {
                self.node(K::RETURN_STMT, |p| {
                    p.bump();
                    p.return_statement()
                })?;
                return Ok(inner.in_case);
            }
            Tk::CfDiscard => self.node(K::DISCARD_STMT, |p| {
                p.bump();
                p.discard()
            })?,
            Tk::CfBreak => {
                self.node(K::BREAK_STMT, |p| {
                    if !flow.can_break {
                        return Err(p.fail(
                            "'break' is not allowed outside of a loop or 'switch' statement.",
                        ));
                    }
                    p.bump();
                    p.semicolon_after("break")
                })?;
                return Ok(inner.in_case);
            }
            Tk::CfContinue => self.node(K::CONTINUE_STMT, |p| {
                if !flow.can_continue {
                    return Err(p.fail("'continue' is not allowed outside of a loop."));
                }
                p.bump();
                p.semicolon_after("continue")
            })?,
            _ => {
                self.read = self.pos;
                let empty = self.node(K::EXPR_STMT, |p| p.expression_statement(block))?;
                if block == Block::ForInit && !empty {
                    return Err(
                        self.fail("The left expression is expected to be a variable declaration.")
                    );
                }
            }
        }
        Ok(false)
    }

    fn semicolon_after(&mut self, after: &str) -> R {
        self.expect(Tk::Semicolon, |p| p.fail_expected_after(";", after))
    }

    /// `(expression)` after `if`, `while` or `switch`.
    fn condition(&mut self, keyword: &str, boolean: bool) -> R {
        self.expect(Tk::ParenthesisOpen, |p| p.fail_expected_after("(", keyword))?;
        if self.expression(Ctx::default())? {
            return Err(if boolean {
                self.fail("Expected a boolean expression.")
            } else {
                self.empty_value()
            });
        }
        self.expect(Tk::ParenthesisClose, |p| p.fail_expected(")"))
    }

    fn return_statement(&mut self) -> R {
        let Some(function) = self.function.as_mut() else {
            return Ok(());
        };
        function.saw_return = true;
        let name = function.name.clone();
        let returns = function.returns.clone();
        let return_array = function.return_array;
        if let Some(shader_type) = &self.shader_type
            && is_stage_function(shader_type, &name)
        {
            return Err(self.fail(&format!(
                "Using 'return' in the '{name}' processor function is incorrect."
            )));
        }
        if self.look()? == Tk::Semicolon {
            self.get()?;
            if let Some(returns) = returns
                && !return_array
            {
                return Err(self.fail(&format!(
                    "Expected 'return' with an expression of type '{returns}'."
                )));
            }
            self.bump();
            return Ok(());
        }
        if returns.is_none() {
            self.get()?;
            return Err(self.fail("'void' function cannot return a value."));
        }
        if self.expression(Ctx::default())? {
            return Err(self.empty_value());
        }
        self.semicolon_after("return")
    }

    fn discard(&mut self) -> R {
        if let Some(shader_type) = &self.shader_type {
            if !matches!(shader_type.as_str(), "canvas_item" | "spatial") {
                let shader_type = shader_type.clone();
                return Err(self.fail(&format!(
                    "Use of 'discard' is not supported for the '{shader_type}' shader type."
                )));
            }
            if let Some(function) = &self.function
                && function.name == "vertex"
            {
                let name = function.name.clone();
                return Err(self.fail(&format!(
                    "'discard' cannot be used within the '{name}' processor function."
                )));
            }
        }
        self.semicolon_after("discard")
    }

    /// A local declaration, from its first token (read).
    fn local(&mut self, mut struct_type: bool) -> R {
        let mut tk = self.kind();
        let constant = tk == Tk::Const;
        if constant {
            self.bump();
            tk = self.get()?;
            struct_type = struct_type || self.is_struct(self.pos);
        }
        let precision = tk.is_precision();
        if precision {
            self.bump();
            tk = self.get()?;
            struct_type = struct_type || self.is_struct(self.pos);
        }
        if constant {
            self.lookahead()?;
        }
        if precision && !tk.is_nonvoid_datatype() {
            return Err(self.fail("Expected variable type after precision modifier."));
        }
        if !struct_type && !tk.is_variable_datatype() {
            return Err(self.fail("Invalid variable type (samplers are not allowed)."));
        }
        self.check_precision(precision, struct_type, tk)?;
        self.bump();
        let mut first = true;
        let mut fixed_array = false;
        loop {
            let tk = self.node(K::DECLARATOR, |p| {
                let mut tk = p.get()?;
                let mut unknown = false;
                if first {
                    if tk != Tk::Identifier && tk != Tk::BracketOpen {
                        return Err(p.fail("Expected an identifier or '[' after type."));
                    }
                    if tk == Tk::BracketOpen {
                        unknown = p.array_size(false)?;
                        fixed_array = true;
                        tk = p.get()?;
                    }
                }
                if tk != Tk::Identifier {
                    return Err(p.fail("Expected an identifier."));
                }
                p.bump();
                tk = p.get()?;
                let mut array = fixed_array;
                if tk == Tk::BracketOpen {
                    unknown = p.array_size(false)? || unknown;
                    array = true;
                    tk = p.get()?;
                }
                if array {
                    if tk == Tk::OpAssign {
                        p.bump();
                        p.array_initializer(unknown, true)?;
                        tk = p.get()?;
                    } else {
                        if unknown {
                            return Err(p.fail("Expected array initialization."));
                        }
                        if constant {
                            return Err(p.fail("Expected initialization of constant."));
                        }
                    }
                } else if tk == Tk::OpAssign {
                    p.bump();
                    if p.expression(Ctx::default())? {
                        return Err(p.empty_value());
                    }
                    tk = p.get()?;
                } else if constant {
                    return Err(p.fail("Expected initialization of constant."));
                }
                Ok(tk)
            })?;
            first = false;
            match tk {
                Tk::Semicolon => {
                    self.bump();
                    return Ok(());
                }
                Tk::Comma => self.bump(),
                _ => return Err(self.fail_expected2(",", ";")),
            }
        }
    }

    /// An expression statement; whether it is empty (`;`).
    fn expression_statement(&mut self, block: Block) -> R<bool> {
        let ctx = Ctx {
            for_expression: block == Block::ForExpression,
            ternary: false,
        };
        loop {
            let empty = self.expression(ctx)?;
            let tk = self.get()?;
            match block {
                Block::ForCondition | Block::ForExpression => {
                    let end = if block == Block::ForCondition {
                        Tk::Semicolon
                    } else {
                        Tk::ParenthesisClose
                    };
                    if tk == Tk::Comma {
                        self.bump();
                        if self.look()? == end {
                            return Err(self.empty_value());
                        }
                        continue;
                    }
                    if tk != end {
                        let end = if end == Tk::Semicolon { ";" } else { ")" };
                        return Err(self.fail_expected2(",", end));
                    }
                }
                _ => {
                    if tk != Tk::Semicolon {
                        return Err(self.fail_expected(";"));
                    }
                }
            }
            self.bump();
            return Ok(empty);
        }
    }

    // ---- Expressions ----

    /// Godot's `_parse_and_reduce_expression`. Whether the expression is
    /// empty: a `;` (or a `)` ending a `for`) where it starts, which Godot
    /// takes as an empty operand.
    fn expression(&mut self, ctx: Ctx) -> R<bool> {
        let mut pending = None;
        let result = self.binary(16, ctx, &mut pending);
        let (empty, _) = result?;
        if let Some(message) = pending {
            return Err(self.fail(message));
        }
        Ok(empty)
    }

    /// Precedence climbing over Godot's operators, reading tokens in the
    /// order Godot's flat loop reads them. Returns whether the operand was
    /// empty, and whether a ternary ended the whole expression.
    fn binary(&mut self, max: u8, ctx: Ctx, pending: &mut Option<&'static str>) -> R<(bool, bool)> {
        let checkpoint = self.checkpoint();
        let empty = self.unary(ctx)?;
        if empty {
            return Ok((true, true));
        }
        loop {
            let tk = self.look()?;
            if ctx.ternary && tk == Tk::Colon {
                return Ok((false, false));
            }
            if !tk.is_operator() {
                return Ok((false, false));
            }
            let Some(priority) = priority(tk) else {
                self.get()?;
                let text = self.tok(self.pos).godot_text();
                return Err(self.fail(&format!("Invalid token for the operator: '{text}'.")));
            };
            if priority > max {
                return Ok((false, false));
            }
            if tk == Tk::Question {
                self.node_at(checkpoint, K::TERNARY_EXPR, |p| {
                    p.get()?;
                    p.bump();
                    let then = Ctx {
                        ternary: true,
                        ..Ctx::default()
                    };
                    if p.expression(then)? {
                        return Err(p.empty_value());
                    }
                    // Without the `:`, Godot goes on to the third part.
                    if p.look()? == Tk::Colon {
                        p.get()?;
                        p.bump();
                    }
                    let otherwise = Ctx {
                        ternary: ctx.ternary,
                        ..Ctx::default()
                    };
                    if p.expression(otherwise)? {
                        return Err(p.empty_value());
                    }
                    Ok(())
                })?;
                return Ok((false, true));
            }
            if tk == Tk::Colon {
                pending.get_or_insert("Missing matching ':' for select operator.");
            }
            let rhs_max = if priority == 16 { 16 } else { priority - 1 };
            let stop = self.node_at(checkpoint, K::BINARY_EXPR, |p| {
                p.get()?;
                p.bump();
                let (empty, stop) = p.binary(rhs_max, ctx, pending)?;
                if empty {
                    // Godot reduces operators by priority, then checks
                    // their operands: a stray `:` before an assignment, or
                    // this one, fails first.
                    if pending.is_some() && (tk == Tk::Colon || priority == 16) {
                        return Err(p.fail("Missing matching ':' for select operator."));
                    }
                    return Err(p.empty_value());
                }
                Ok(stop)
            })?;
            if stop {
                return Ok((false, true));
            }
        }
    }

    /// Prefix operators, an operand and what follows it. Whether the
    /// operand is empty.
    fn unary(&mut self, ctx: Ctx) -> R<bool> {
        let tk = self.get()?;
        match tk {
            Tk::OpAdd
            | Tk::OpSub
            | Tk::OpNot
            | Tk::OpBitInvert
            | Tk::OpIncrement
            | Tk::OpDecrement => {
                return self.node(K::PREFIX_EXPR, |p| {
                    p.bump();
                    if p.unary(ctx)? {
                        return Err(p.empty_value());
                    }
                    Ok(false)
                });
            }
            Tk::Semicolon => {
                // An empty operand: Godot only rejects it by its type
                // (`void`), where a value is needed.
                self.read = self.pos;
                return Ok(true);
            }
            Tk::ParenthesisClose if ctx.for_expression => {
                self.read = self.pos;
                return Ok(true);
            }
            _ => {}
        }
        let checkpoint = self.checkpoint();
        self.operand(tk)?;
        self.postfix(checkpoint)?;
        Ok(false)
    }

    fn operand(&mut self, tk: Tk) -> R {
        match tk {
            Tk::ParenthesisOpen => self.node(K::PAREN_EXPR, |p| {
                p.bump();
                p.expression(Ctx::default())?;
                p.expect(Tk::ParenthesisClose, |p| {
                    p.fail("Expected ')' in expression.")
                })
            }),
            Tk::FloatConstant | Tk::IntConstant | Tk::UintConstant | Tk::True | Tk::False => self
                .node(K::LITERAL, |p| {
                    p.bump();
                    Ok(())
                }),
            Tk::TypeVoid => Err(self.fail("Void value not allowed in expression.")),
            Tk::CurlyBracketOpen => self.node(K::INITIALIZER_LIST, |p| {
                p.node(K::ARG_LIST, |p| {
                    p.bump();
                    p.elements(true)
                })
            }),
            _ if tk.is_nonvoid_datatype() => {
                let checkpoint = self.checkpoint();
                self.bump();
                match self.get()? {
                    Tk::BracketOpen => self.node_at(checkpoint, K::ARRAY_CONSTRUCTOR, |p| {
                        if !tk.is_variable_datatype() {
                            return Err(p.fail("Invalid data type for the array."));
                        }
                        p.array_size(false)?;
                        if p.get()? != Tk::ParenthesisOpen {
                            return Err(p.fail("Expected array initialization."));
                        }
                        p.node(K::ARG_LIST, |p| {
                            p.bump();
                            p.elements(false)
                        })
                    }),
                    Tk::ParenthesisOpen => self.node_at(checkpoint, K::CALL_EXPR, Self::arguments),
                    _ => Err(self.fail("Expected '(' after the type name.")),
                }
            }
            Tk::Identifier => {
                let checkpoint = self.checkpoint();
                let members = self.struct_members(self.pos);
                self.node(K::NAME_REF, |p| {
                    p.bump();
                    p.look()?;
                    Ok(())
                })?;
                if self.look()? != Tk::ParenthesisOpen {
                    return Ok(());
                }
                self.get()?;
                let Some(members) = members else {
                    return self.node_at(checkpoint, K::CALL_EXPR, Self::arguments);
                };
                // A struct's constructor: one value per member.
                self.node_at(checkpoint, K::CALL_EXPR, |p| {
                    p.node(K::ARG_LIST, |p| {
                        p.bump();
                        for member in 0..members {
                            if p.expression(Ctx::default())? {
                                return Err(p.empty_value());
                            }
                            if member + 1 < members {
                                p.expect(Tk::Comma, |p| p.fail_expected(","))?;
                            }
                        }
                        p.expect(Tk::ParenthesisClose, |p| p.fail_expected(")"))
                    })
                })
            }
            _ => {
                let text = self.tok(self.pos).godot_text();
                Err(self.fail(&format!("Expected expression, found: '{text}'.")))
            }
        }
    }

    /// `(a, b)` after a callee: `_parse_function_arguments`.
    fn arguments(&mut self) -> R {
        self.node(K::ARG_LIST, |p| {
            p.bump();
            if p.look()? == Tk::ParenthesisClose {
                p.get()?;
                p.bump();
                return Ok(());
            }
            loop {
                p.expression(Ctx::default())?;
                match p.get()? {
                    Tk::ParenthesisClose => {
                        p.bump();
                        return Ok(());
                    }
                    Tk::Comma => p.bump(),
                    _ => return Err(p.fail("Expected ',' or ')' after argument.")),
                }
            }
        })
    }

    fn postfix(&mut self, checkpoint: Checkpoint) -> R {
        loop {
            match self.look()? {
                Tk::Period => {
                    let member = self.node_at(checkpoint, K::MEMBER_EXPR, |p| {
                        p.get()?;
                        p.bump();
                        p.identifier()
                    })?;
                    let Some(member) = member else {
                        return Err(self.fail("Expected an identifier as a member."));
                    };
                    // `array.length()`: the only method, on arrays.
                    if member == "length" && self.look()? == Tk::ParenthesisOpen {
                        self.get()?;
                        self.node_at(checkpoint, K::CALL_EXPR, Self::arguments)?;
                    }
                }
                Tk::BracketOpen => self.node_at(checkpoint, K::INDEX_EXPR, |p| {
                    p.get()?;
                    p.bump();
                    if p.expression(Ctx::default())? {
                        return Err(p.empty_value());
                    }
                    p.expect(Tk::BracketClose, |p| p.fail_expected("]"))
                })?,
                Tk::OpIncrement | Tk::OpDecrement => {
                    self.node_at(checkpoint, K::POSTFIX_EXPR, |p| {
                        p.get()?;
                        p.bump();
                        Ok(())
                    })?
                }
                _ => return Ok(()),
            }
        }
    }
}
