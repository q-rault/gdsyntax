//! The shader tokenizer: a port of `ShaderLanguage::_get_token`, run on the
//! code as Godot's preprocessor hands it over (comments removed).

/// Godot's token types, in Godot's order (`ShaderLanguage::TokenType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
#[allow(dead_code)] // All of Godot's, for their names.
pub(crate) enum Tk {
    Empty,
    Identifier,
    True,
    False,
    FloatConstant,
    IntConstant,
    UintConstant,
    StringConstant,
    TypeVoid,
    TypeBool,
    TypeBvec2,
    TypeBvec3,
    TypeBvec4,
    TypeInt,
    TypeIvec2,
    TypeIvec3,
    TypeIvec4,
    TypeUint,
    TypeUvec2,
    TypeUvec3,
    TypeUvec4,
    TypeFloat,
    TypeVec2,
    TypeVec3,
    TypeVec4,
    TypeMat2,
    TypeMat3,
    TypeMat4,
    TypeSampler2D,
    TypeIsampler2D,
    TypeUsampler2D,
    TypeSampler2DArray,
    TypeIsampler2DArray,
    TypeUsampler2DArray,
    TypeSampler3D,
    TypeIsampler3D,
    TypeUsampler3D,
    TypeSamplerCube,
    TypeSamplerCubeArray,
    TypeSamplerExt,
    InterpolationFlat,
    InterpolationSmooth,
    Const,
    Struct,
    PrecisionLow,
    PrecisionMid,
    PrecisionHigh,
    OpEqual,
    OpNotEqual,
    OpLess,
    OpLessEqual,
    OpGreater,
    OpGreaterEqual,
    OpAnd,
    OpOr,
    OpNot,
    OpAdd,
    OpSub,
    OpMul,
    OpDiv,
    OpMod,
    OpShiftLeft,
    OpShiftRight,
    OpAssign,
    OpAssignAdd,
    OpAssignSub,
    OpAssignMul,
    OpAssignDiv,
    OpAssignMod,
    OpAssignShiftLeft,
    OpAssignShiftRight,
    OpAssignBitAnd,
    OpAssignBitOr,
    OpAssignBitXor,
    OpBitAnd,
    OpBitOr,
    OpBitXor,
    OpBitInvert,
    OpIncrement,
    OpDecrement,
    CfIf,
    CfElse,
    CfFor,
    CfWhile,
    CfDo,
    CfSwitch,
    CfCase,
    CfDefault,
    CfBreak,
    CfContinue,
    CfReturn,
    CfDiscard,
    BracketOpen,
    BracketClose,
    CurlyBracketOpen,
    CurlyBracketClose,
    ParenthesisOpen,
    ParenthesisClose,
    Question,
    Comma,
    Colon,
    Semicolon,
    Period,
    Uniform,
    UniformGroup,
    Instance,
    Global,
    Varying,
    ArgIn,
    ArgOut,
    ArgInout,
    RenderMode,
    StencilMode,
    HintDefaultWhiteTexture,
    HintDefaultBlackTexture,
    HintDefaultTransparentTexture,
    HintNormalTexture,
    HintRoughnessNormalTexture,
    HintRoughnessR,
    HintRoughnessG,
    HintRoughnessB,
    HintRoughnessA,
    HintRoughnessGray,
    HintAnisotropyTexture,
    HintSourceColor,
    HintColorConversionDisabled,
    HintRange,
    HintEnum,
    HintInstanceIndex,
    HintScreenTexture,
    HintNormalRoughnessTexture,
    HintDepthTexture,
    HintBlitSource0,
    HintBlitSource1,
    HintBlitSource2,
    HintBlitSource3,
    FilterNearest,
    FilterLinear,
    FilterNearestMipmap,
    FilterLinearMipmap,
    FilterNearestMipmapAnisotropic,
    FilterLinearMipmapAnisotropic,
    RepeatEnable,
    RepeatDisable,
    HintNoStorage,
    HintNoEditor,
    ShaderType,
    Cursor,
    Error,
    Eof,
}

/// `ShaderLanguage::token_names` as Godot 4.8 has it: the array misses
/// `STENCIL_MODE`, so every name from there on is the next token's, and
/// `EOF` has none. Godot's messages print these names.
const GODOT_NAMES: [&str; 150] = [
    "EMPTY",
    "IDENTIFIER",
    "TRUE",
    "FALSE",
    "FLOAT_CONSTANT",
    "INT_CONSTANT",
    "UINT_CONSTANT",
    "STRING_CONSTANT",
    "TYPE_VOID",
    "TYPE_BOOL",
    "TYPE_BVEC2",
    "TYPE_BVEC3",
    "TYPE_BVEC4",
    "TYPE_INT",
    "TYPE_IVEC2",
    "TYPE_IVEC3",
    "TYPE_IVEC4",
    "TYPE_UINT",
    "TYPE_UVEC2",
    "TYPE_UVEC3",
    "TYPE_UVEC4",
    "TYPE_FLOAT",
    "TYPE_VEC2",
    "TYPE_VEC3",
    "TYPE_VEC4",
    "TYPE_MAT2",
    "TYPE_MAT3",
    "TYPE_MAT4",
    "TYPE_SAMPLER2D",
    "TYPE_ISAMPLER2D",
    "TYPE_USAMPLER2D",
    "TYPE_SAMPLER2DARRAY",
    "TYPE_ISAMPLER2DARRAY",
    "TYPE_USAMPLER2DARRAY",
    "TYPE_SAMPLER3D",
    "TYPE_ISAMPLER3D",
    "TYPE_USAMPLER3D",
    "TYPE_SAMPLERCUBE",
    "TYPE_SAMPLERCUBEARRAY",
    "TYPE_SAMPLEREXT",
    "INTERPOLATION_FLAT",
    "INTERPOLATION_SMOOTH",
    "CONST",
    "STRUCT",
    "PRECISION_LOW",
    "PRECISION_MID",
    "PRECISION_HIGH",
    "OP_EQUAL",
    "OP_NOT_EQUAL",
    "OP_LESS",
    "OP_LESS_EQUAL",
    "OP_GREATER",
    "OP_GREATER_EQUAL",
    "OP_AND",
    "OP_OR",
    "OP_NOT",
    "OP_ADD",
    "OP_SUB",
    "OP_MUL",
    "OP_DIV",
    "OP_MOD",
    "OP_SHIFT_LEFT",
    "OP_SHIFT_RIGHT",
    "OP_ASSIGN",
    "OP_ASSIGN_ADD",
    "OP_ASSIGN_SUB",
    "OP_ASSIGN_MUL",
    "OP_ASSIGN_DIV",
    "OP_ASSIGN_MOD",
    "OP_ASSIGN_SHIFT_LEFT",
    "OP_ASSIGN_SHIFT_RIGHT",
    "OP_ASSIGN_BIT_AND",
    "OP_ASSIGN_BIT_OR",
    "OP_ASSIGN_BIT_XOR",
    "OP_BIT_AND",
    "OP_BIT_OR",
    "OP_BIT_XOR",
    "OP_BIT_INVERT",
    "OP_INCREMENT",
    "OP_DECREMENT",
    "CF_IF",
    "CF_ELSE",
    "CF_FOR",
    "CF_WHILE",
    "CF_DO",
    "CF_SWITCH",
    "CF_CASE",
    "CF_DEFAULT",
    "CF_BREAK",
    "CF_CONTINUE",
    "CF_RETURN",
    "CF_DISCARD",
    "BRACKET_OPEN",
    "BRACKET_CLOSE",
    "CURLY_BRACKET_OPEN",
    "CURLY_BRACKET_CLOSE",
    "PARENTHESIS_OPEN",
    "PARENTHESIS_CLOSE",
    "QUESTION",
    "COMMA",
    "COLON",
    "SEMICOLON",
    "PERIOD",
    "UNIFORM",
    "UNIFORM_GROUP",
    "INSTANCE",
    "GLOBAL",
    "VARYING",
    "ARG_IN",
    "ARG_OUT",
    "ARG_INOUT",
    "RENDER_MODE",
    "HINT_DEFAULT_WHITE_TEXTURE",
    "HINT_DEFAULT_BLACK_TEXTURE",
    "HINT_DEFAULT_TRANSPARENT_TEXTURE",
    "HINT_NORMAL_TEXTURE",
    "HINT_ROUGHNESS_NORMAL_TEXTURE",
    "HINT_ROUGHNESS_R",
    "HINT_ROUGHNESS_G",
    "HINT_ROUGHNESS_B",
    "HINT_ROUGHNESS_A",
    "HINT_ROUGHNESS_GRAY",
    "HINT_ANISOTROPY_TEXTURE",
    "HINT_SOURCE_COLOR",
    "HINT_COLOR_CONVERSION_DISABLED",
    "HINT_RANGE",
    "HINT_ENUM",
    "HINT_INSTANCE_INDEX",
    "HINT_SCREEN_TEXTURE",
    "HINT_NORMAL_ROUGHNESS_TEXTURE",
    "HINT_DEPTH_TEXTURE",
    "HINT_BLIT_SOURCE0",
    "HINT_BLIT_SOURCE1",
    "HINT_BLIT_SOURCE2",
    "HINT_BLIT_SOURCE3",
    "FILTER_NEAREST",
    "FILTER_LINEAR",
    "FILTER_NEAREST_MIPMAP",
    "FILTER_LINEAR_MIPMAP",
    "FILTER_NEAREST_MIPMAP_ANISOTROPIC",
    "FILTER_LINEAR_MIPMAP_ANISOTROPIC",
    "REPEAT_ENABLE",
    "REPEAT_DISABLE",
    "NO_STORAGE",
    "NO_EDITOR",
    "SHADER_TYPE",
    "CURSOR",
    "ERROR",
    "EOF",
    "",
];

const KEYWORDS: &[(&str, Tk)] = &[
    ("true", Tk::True),
    ("false", Tk::False),
    ("void", Tk::TypeVoid),
    ("bool", Tk::TypeBool),
    ("bvec2", Tk::TypeBvec2),
    ("bvec3", Tk::TypeBvec3),
    ("bvec4", Tk::TypeBvec4),
    ("int", Tk::TypeInt),
    ("ivec2", Tk::TypeIvec2),
    ("ivec3", Tk::TypeIvec3),
    ("ivec4", Tk::TypeIvec4),
    ("uint", Tk::TypeUint),
    ("uvec2", Tk::TypeUvec2),
    ("uvec3", Tk::TypeUvec3),
    ("uvec4", Tk::TypeUvec4),
    ("float", Tk::TypeFloat),
    ("vec2", Tk::TypeVec2),
    ("vec3", Tk::TypeVec3),
    ("vec4", Tk::TypeVec4),
    ("mat2", Tk::TypeMat2),
    ("mat3", Tk::TypeMat3),
    ("mat4", Tk::TypeMat4),
    ("sampler2D", Tk::TypeSampler2D),
    ("isampler2D", Tk::TypeIsampler2D),
    ("usampler2D", Tk::TypeUsampler2D),
    ("sampler2DArray", Tk::TypeSampler2DArray),
    ("isampler2DArray", Tk::TypeIsampler2DArray),
    ("usampler2DArray", Tk::TypeUsampler2DArray),
    ("sampler3D", Tk::TypeSampler3D),
    ("isampler3D", Tk::TypeIsampler3D),
    ("usampler3D", Tk::TypeUsampler3D),
    ("samplerCube", Tk::TypeSamplerCube),
    ("samplerCubeArray", Tk::TypeSamplerCubeArray),
    ("samplerExternalOES", Tk::TypeSamplerExt),
    ("flat", Tk::InterpolationFlat),
    ("smooth", Tk::InterpolationSmooth),
    ("lowp", Tk::PrecisionLow),
    ("mediump", Tk::PrecisionMid),
    ("highp", Tk::PrecisionHigh),
    ("uniform", Tk::Uniform),
    ("group_uniforms", Tk::UniformGroup),
    ("varying", Tk::Varying),
    ("const", Tk::Const),
    ("struct", Tk::Struct),
    ("shader_type", Tk::ShaderType),
    ("render_mode", Tk::RenderMode),
    ("stencil_mode", Tk::StencilMode),
    ("instance", Tk::Instance),
    ("global", Tk::Global),
    ("if", Tk::CfIf),
    ("else", Tk::CfElse),
    ("for", Tk::CfFor),
    ("while", Tk::CfWhile),
    ("do", Tk::CfDo),
    ("switch", Tk::CfSwitch),
    ("case", Tk::CfCase),
    ("default", Tk::CfDefault),
    ("break", Tk::CfBreak),
    ("continue", Tk::CfContinue),
    ("return", Tk::CfReturn),
    ("discard", Tk::CfDiscard),
    ("in", Tk::ArgIn),
    ("out", Tk::ArgOut),
    ("inout", Tk::ArgInout),
    ("source_color", Tk::HintSourceColor),
    ("color_conversion_disabled", Tk::HintColorConversionDisabled),
    ("hint_range", Tk::HintRange),
    ("hint_enum", Tk::HintEnum),
    ("instance_index", Tk::HintInstanceIndex),
    ("hint_normal", Tk::HintNormalTexture),
    ("hint_default_white", Tk::HintDefaultWhiteTexture),
    ("hint_default_black", Tk::HintDefaultBlackTexture),
    (
        "hint_default_transparent",
        Tk::HintDefaultTransparentTexture,
    ),
    ("hint_anisotropy", Tk::HintAnisotropyTexture),
    ("hint_roughness_r", Tk::HintRoughnessR),
    ("hint_roughness_g", Tk::HintRoughnessG),
    ("hint_roughness_b", Tk::HintRoughnessB),
    ("hint_roughness_a", Tk::HintRoughnessA),
    ("hint_roughness_normal", Tk::HintRoughnessNormalTexture),
    ("hint_roughness_gray", Tk::HintRoughnessGray),
    ("hint_screen_texture", Tk::HintScreenTexture),
    (
        "hint_normal_roughness_texture",
        Tk::HintNormalRoughnessTexture,
    ),
    ("hint_depth_texture", Tk::HintDepthTexture),
    ("hint_blit_source0", Tk::HintBlitSource0),
    ("hint_blit_source1", Tk::HintBlitSource1),
    ("hint_blit_source2", Tk::HintBlitSource2),
    ("hint_blit_source3", Tk::HintBlitSource3),
    ("filter_nearest", Tk::FilterNearest),
    ("filter_linear", Tk::FilterLinear),
    ("filter_nearest_mipmap", Tk::FilterNearestMipmap),
    ("filter_linear_mipmap", Tk::FilterLinearMipmap),
    (
        "filter_nearest_mipmap_anisotropic",
        Tk::FilterNearestMipmapAnisotropic,
    ),
    (
        "filter_linear_mipmap_anisotropic",
        Tk::FilterLinearMipmapAnisotropic,
    ),
    ("repeat_enable", Tk::RepeatEnable),
    ("repeat_disable", Tk::RepeatDisable),
    // Godot 4.8 and newer.
    ("no_storage", Tk::HintNoStorage),
    ("no_editor", Tk::HintNoEditor),
];

impl Tk {
    pub(crate) fn godot_name(self) -> &'static str {
        GODOT_NAMES[self as usize]
    }

    pub(crate) fn is_datatype(self) -> bool {
        (Tk::TypeVoid..=Tk::TypeSamplerExt).contains(&self)
    }

    pub(crate) fn is_nonvoid_datatype(self) -> bool {
        self.is_datatype() && self != Tk::TypeVoid
    }

    /// A data type a variable can have: not `void`, not a sampler.
    pub(crate) fn is_variable_datatype(self) -> bool {
        (Tk::TypeBool..=Tk::TypeMat4).contains(&self)
    }

    pub(crate) fn is_sampler(self) -> bool {
        (Tk::TypeSampler2D..=Tk::TypeSamplerExt).contains(&self)
    }

    pub(crate) fn is_boolean_type(self) -> bool {
        (Tk::TypeBool..=Tk::TypeBvec4).contains(&self)
    }

    pub(crate) fn is_precision(self) -> bool {
        matches!(
            self,
            Tk::PrecisionLow | Tk::PrecisionMid | Tk::PrecisionHigh
        )
    }

    pub(crate) fn is_interpolation(self) -> bool {
        matches!(self, Tk::InterpolationFlat | Tk::InterpolationSmooth)
    }

    pub(crate) fn is_arg_qualifier(self) -> bool {
        matches!(self, Tk::ArgIn | Tk::ArgOut | Tk::ArgInout)
    }

    pub(crate) fn is_hint(self) -> bool {
        (Tk::HintDefaultWhiteTexture..=Tk::HintNoEditor).contains(&self)
    }

    pub(crate) fn is_integer_constant(self) -> bool {
        matches!(self, Tk::IntConstant | Tk::UintConstant)
    }

    /// `ShaderLanguage::is_token_operator`.
    pub(crate) fn is_operator(self) -> bool {
        (Tk::OpEqual..=Tk::OpDecrement).contains(&self) || matches!(self, Tk::Question | Tk::Colon)
    }

    pub(crate) fn is_assign(self) -> bool {
        (Tk::OpAssign..=Tk::OpAssignBitXor).contains(&self)
    }
}

/// A token of the comment-free code.
#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub tk: Tk,
    /// Byte range in the original source. A block comment between two
    /// characters disappears before Godot tokenizes, so `a/**/b` is one
    /// identifier covering the comment.
    pub start: usize,
    pub end: usize,
    /// The token's text with comments removed: an identifier's name, a
    /// string's content, an error's message.
    pub text: String,
    /// A number's value.
    pub value: f64,
}

impl Token {
    /// `ShaderLanguage::get_token_text`.
    pub(crate) fn godot_text(&self) -> String {
        let name = self.tk.godot_name();
        match self.tk {
            Tk::IntConstant | Tk::UintConstant | Tk::FloatConstant => {
                format!("{name}({})", self.value)
            }
            Tk::Identifier | Tk::Error => format!("{name}({})", self.text),
            _ => name.to_string(),
        }
    }
}

/// What Godot's preprocessor does to a shader without directives: comments
/// removed, newlines kept.
pub(crate) struct Stripped {
    pub chars: Vec<char>,
    /// The source offset of each character, and the source's end.
    pub offsets: Vec<usize>,
    /// "Block comment mismatch": the 1-based line Godot reports.
    pub comment_error: Option<usize>,
    /// The code has a `#`: a directive Godot's preprocessor runs.
    pub has_directive: bool,
}

/// `ShaderPreprocessor::CommentRemover::strip`, which also drops the lines
/// of directives (`#...`, with `\` continuations) so that the parser sees
/// the code around them.
pub(crate) fn strip(source: &str, from: usize) -> Stripped {
    let code: Vec<(usize, char)> = source[from..]
        .char_indices()
        .map(|(i, c)| (i + from, c))
        .collect();
    let mut chars = Vec::with_capacity(code.len());
    let mut offsets = Vec::with_capacity(code.len() + 1);
    let mut index = 0;
    let mut line = 0;
    let mut comment_line_open = 0;
    let mut comments_open: i32 = 0;
    let mut strings_open: i32 = 0;
    let peek = |index: usize| code.get(index).map_or('\0', |&(_, c)| c);
    while index < code.len() {
        let (at, c) = code[index];
        index += 1;
        if c == '"' {
            if strings_open <= 0 {
                strings_open += 1;
            } else {
                strings_open -= 1;
            }
            chars.push(c);
            offsets.push(at);
        } else if c == '/' && strings_open == 0 {
            let p = peek(index);
            if p == '/' {
                // advance('\n')
                while index < code.len() {
                    let (at, c) = code[index];
                    index += 1;
                    if c == '\n' {
                        line += 1;
                        chars.push('\n');
                        offsets.push(at);
                        break;
                    }
                }
            } else if p == '*' {
                index += 1;
                comment_line_open = line;
                comments_open += 1;
                // while (advance('*')) { if (peek() == '/') ... }
                loop {
                    let mut found = false;
                    while index < code.len() {
                        let (at, c) = code[index];
                        index += 1;
                        if c == '\n' {
                            line += 1;
                            chars.push('\n');
                            offsets.push(at);
                        }
                        if c == '*' {
                            found = true;
                            break;
                        }
                    }
                    if !found {
                        break;
                    }
                    if peek(index) == '/' {
                        comments_open -= 1;
                        index += 1;
                        break;
                    }
                }
            } else {
                chars.push(c);
                offsets.push(at);
            }
        } else if c == '*' && strings_open == 0 {
            if peek(index) == '/' {
                comment_line_open = line;
                comments_open -= 1;
            } else {
                chars.push(c);
                offsets.push(at);
            }
        } else {
            if c == '\n' {
                line += 1;
            }
            chars.push(c);
            offsets.push(at);
        }
    }
    offsets.push(source.len());

    // Directives: Godot's preprocessor handles any `#`. Drop the lines that
    // start with one, so the parser sees the code they hold up.
    let has_directive = chars.contains(&'#');
    if has_directive {
        let mut kept_chars = Vec::with_capacity(chars.len());
        let mut kept_offsets = Vec::with_capacity(offsets.len());
        let mut i = 0;
        let mut line_start = true;
        while i < chars.len() {
            let c = chars[i];
            if c == '#' && line_start {
                // Up to the end of the line, joining `\` continuations.
                while i < chars.len() && chars[i] != '\n' {
                    if chars[i] == '\\' {
                        let mut j = i + 1;
                        while j < chars.len()
                            && (chars[j] == '\r' || chars[j] == ' ' || chars[j] == '\t')
                        {
                            j += 1;
                        }
                        if j < chars.len() && chars[j] == '\n' {
                            kept_chars.push('\n');
                            kept_offsets.push(offsets[j]);
                            i = j + 1;
                            continue;
                        }
                    }
                    i += 1;
                }
                continue;
            }
            if c == '\n' {
                line_start = true;
            } else if !matches!(c, ' ' | '\t' | '\r') {
                line_start = false;
            }
            kept_chars.push(c);
            kept_offsets.push(offsets[i]);
            i += 1;
        }
        kept_offsets.push(source.len());
        chars = kept_chars;
        offsets = kept_offsets;
    }

    Stripped {
        chars,
        offsets,
        comment_error: (comments_open != 0).then_some(comment_line_open + 1),
        has_directive,
    }
}

fn is_identifier_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Tokenize comment-free code, as `_get_token` does call after call. An
/// error token covers the text Godot stopped at, and lexing goes on after
/// it so the tree holds everything; the last token is `Eof`.
pub(crate) fn tokenize(stripped: &Stripped) -> Vec<Token> {
    let chars = &stripped.chars;
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let mut tokens = Vec::new();
    let mut i = 0;
    let mut make = |tk: Tk, start: usize, end: usize, text: String, value: f64| {
        tokens.push(Token {
            tk,
            start: stripped.offsets[start],
            end: if end > start {
                stripped.offsets[end - 1] + chars[end - 1].len_utf8()
            } else {
                stripped.offsets[start]
            },
            text,
            value,
        });
    };
    loop {
        let c = at(i);
        let start = i;
        if i >= chars.len() || c == '\0' {
            make(Tk::Eof, start, start, String::new(), 0.0);
            break;
        }
        i += 1;
        let simple = |tk: Tk| Some(tk);
        let two = |next: char, yes: Tk, no: Tk, i: &mut usize| {
            if at(*i) == next {
                *i += 1;
                yes
            } else {
                no
            }
        };
        let tk = match c {
            '\t' | '\r' | ' ' | '\n' => None,
            '/' => simple(two('=', Tk::OpAssignDiv, Tk::OpDiv, &mut i)),
            '=' => simple(two('=', Tk::OpEqual, Tk::OpAssign, &mut i)),
            '<' => simple(if at(i) == '=' {
                i += 1;
                Tk::OpLessEqual
            } else if at(i) == '<' {
                i += 1;
                two('=', Tk::OpAssignShiftLeft, Tk::OpShiftLeft, &mut i)
            } else {
                Tk::OpLess
            }),
            '>' => simple(if at(i) == '=' {
                i += 1;
                Tk::OpGreaterEqual
            } else if at(i) == '>' {
                i += 1;
                two('=', Tk::OpAssignShiftRight, Tk::OpShiftRight, &mut i)
            } else {
                Tk::OpGreater
            }),
            '!' => simple(two('=', Tk::OpNotEqual, Tk::OpNot, &mut i)),
            '"' => {
                let mut content = String::new();
                let mut previous_backslash = false;
                let mut error = None;
                loop {
                    let c = at(i);
                    if i >= chars.len() || c == '\0' {
                        error = Some("EOF reached before string termination.");
                        break;
                    }
                    let mut ended = false;
                    match c {
                        '"' => {
                            if previous_backslash {
                                content.push('"');
                                previous_backslash = false;
                            } else {
                                ended = true;
                            }
                        }
                        '\\' => {
                            if previous_backslash {
                                content.push('\\');
                            }
                            previous_backslash = !previous_backslash;
                        }
                        '\n' => {
                            error = Some("Unexpected end of string.");
                            break;
                        }
                        _ => {
                            if previous_backslash {
                                i += 1;
                                error = Some("Only \\\" and \\\\ escape characters supported.");
                                break;
                            }
                            content.push(c);
                        }
                    }
                    i += 1;
                    if ended {
                        break;
                    }
                }
                match error {
                    Some(message) => {
                        make(Tk::Error, start, i, message.to_string(), 0.0);
                        continue;
                    }
                    None => {
                        make(Tk::StringConstant, start, i, content, 0.0);
                        continue;
                    }
                }
            }
            '{' => simple(Tk::CurlyBracketOpen),
            '}' => simple(Tk::CurlyBracketClose),
            '[' => simple(Tk::BracketOpen),
            ']' => simple(Tk::BracketClose),
            '(' => simple(Tk::ParenthesisOpen),
            ')' => simple(Tk::ParenthesisClose),
            ',' => simple(Tk::Comma),
            ';' => simple(Tk::Semicolon),
            '?' => simple(Tk::Question),
            ':' => simple(Tk::Colon),
            '^' => simple(two('=', Tk::OpAssignBitXor, Tk::OpBitXor, &mut i)),
            '~' => simple(Tk::OpBitInvert),
            '&' => simple(if at(i) == '=' {
                i += 1;
                Tk::OpAssignBitAnd
            } else {
                two('&', Tk::OpAnd, Tk::OpBitAnd, &mut i)
            }),
            '|' => simple(if at(i) == '=' {
                i += 1;
                Tk::OpAssignBitOr
            } else {
                two('|', Tk::OpOr, Tk::OpBitOr, &mut i)
            }),
            '*' => simple(two('=', Tk::OpAssignMul, Tk::OpMul, &mut i)),
            '+' => simple(if at(i) == '=' {
                i += 1;
                Tk::OpAssignAdd
            } else {
                two('+', Tk::OpIncrement, Tk::OpAdd, &mut i)
            }),
            '-' => simple(if at(i) == '=' {
                i += 1;
                Tk::OpAssignSub
            } else {
                two('-', Tk::OpDecrement, Tk::OpSub, &mut i)
            }),
            '%' => simple(two('=', Tk::OpAssignMod, Tk::OpMod, &mut i)),
            '@' => {
                // Include markers come from the preprocessor; in a file
                // they are an error unless well formed, which the caller
                // treats like a directive.
                let message = if at(i) == '@' && at(i + 1) == '<' {
                    "Invalid include exit hint @@< without matching enter hint."
                } else {
                    "Invalid include enter/exit hint token (@@> and @@<)"
                };
                make(Tk::Error, start, i, message.to_string(), 0.0);
                continue;
            }
            _ => {
                i -= 1;
                if c.is_ascii_digit() || (c == '.' && at(i + 1).is_ascii_digit()) {
                    let (token, length) = number(chars, i);
                    match token {
                        Ok((tk, value)) => {
                            make(tk, start, i + length, String::new(), value);
                        }
                        Err(message) => {
                            make(Tk::Error, start, i + length, message.to_string(), 0.0);
                        }
                    }
                    i += length;
                    continue;
                }
                if c == '.' {
                    i += 1;
                    make(Tk::Period, start, i, String::new(), 0.0);
                    continue;
                }
                if is_identifier_char(c) {
                    let mut text = String::new();
                    while is_identifier_char(at(i)) {
                        text.push(at(i));
                        i += 1;
                    }
                    let tk = KEYWORDS
                        .iter()
                        .find(|(word, _)| *word == text)
                        .map_or(Tk::Identifier, |&(_, tk)| tk);
                    make(tk, start, i, text, 0.0);
                    continue;
                }
                i += 1;
                let message = if (c as u32) > 32 {
                    format!("Tokenizer: Unknown character #{}: '{c}'", c as u32)
                } else {
                    format!("Tokenizer: Unknown character #{}", c as u32)
                };
                make(Tk::Error, start, i, message, 0.0);
                continue;
            }
        };
        if let Some(tk) = tk {
            make(tk, start, i, String::new(), 0.0);
        }
    }
    tokens
}

/// A number at `start`: the token and its length, or Godot's message and
/// the length of the text it read.
fn number(chars: &[char], start: usize) -> (Result<(Tk, f64), &'static str>, usize) {
    #[derive(Clone, Copy, PartialEq)]
    enum Case {
        All,
        HexaPeriod,
        Exponent,
        SignAfterExponent,
        None,
    }
    let suffix = |case: Case, c: char| match case {
        Case::All => matches!(c, '.' | 'x' | 'e' | 'f' | 'u' | '-' | '+'),
        Case::HexaPeriod => matches!(c, 'e' | 'f' | 'u'),
        Case::Exponent => matches!(c, 'f' | '-' | '+'),
        Case::SignAfterExponent => c == 'f',
        Case::None => false,
    };
    let at = |i: usize| chars.get(start + i).copied().unwrap_or('\0');
    let mut hexa_found = false;
    let mut period_found = false;
    let mut exponent_found = false;
    let mut float_suffix_found = false;
    let mut uint_suffix_found = false;
    let mut end_suffix_found = false;
    let mut case = Case::All;
    let mut text = String::new();
    let mut i = 0;
    let mut digit_after_exp = false;
    loop {
        let symbol = at(i).to_ascii_lowercase();
        let mut error = false;
        if symbol.is_ascii_digit() {
            if exponent_found {
                digit_after_exp = true;
            }
            if end_suffix_found {
                error = true;
            }
        } else if (symbol as u32) < 0x7F && suffix(case, symbol) {
            if symbol == 'x' {
                hexa_found = true;
                case = Case::HexaPeriod;
            } else if symbol == '.' {
                period_found = true;
                case = Case::HexaPeriod;
            } else if symbol == 'e' && !hexa_found {
                exponent_found = true;
                case = Case::Exponent;
            } else if symbol == 'f' && !hexa_found {
                if !period_found && !exponent_found {
                    error = true;
                }
                float_suffix_found = true;
                end_suffix_found = true;
                case = Case::None;
            } else if symbol == 'u' {
                uint_suffix_found = true;
                end_suffix_found = true;
                case = Case::None;
            } else if symbol == '-' || symbol == '+' {
                if exponent_found {
                    case = Case::SignAfterExponent;
                } else {
                    break;
                }
            }
        } else if !hexa_found || !symbol.is_ascii_hexdigit() {
            if is_identifier_char(symbol) {
                error = true;
            } else {
                break;
            }
        }
        if error {
            let message = if hexa_found {
                "Invalid (hexadecimal) numeric constant"
            } else if period_found || exponent_found || float_suffix_found {
                "Invalid (float) numeric constant"
            } else if uint_suffix_found {
                "Invalid (unsigned integer) numeric constant"
            } else {
                "Invalid (integer) numeric constant"
            };
            return (Err(message), i + 1);
        }
        text.push(symbol);
        i += 1;
    }
    let length = i;
    let last = text.chars().last().unwrap_or('\0');
    let float = || "Invalid (float) numeric constant";
    if hexa_found {
        if uint_suffix_found {
            text.pop();
        }
        if text.chars().count() > 10 || !is_valid_hex_number(&text) {
            return (Err("Invalid (hexadecimal) numeric constant"), length);
        }
        let value = i64::from_str_radix(&text[2..], 16).unwrap_or(0) as f64;
        let tk = if uint_suffix_found {
            Tk::UintConstant
        } else {
            Tk::IntConstant
        };
        return (Ok((tk, value)), length);
    }
    if period_found || exponent_found || float_suffix_found {
        if exponent_found && (!digit_after_exp || (!last.is_ascii_digit() && last != 'f')) {
            return (Err(float()), length);
        }
        if period_found {
            if float_suffix_found {
                if last != 'f' {
                    return (Err(float()), length);
                }
            } else if last != '.' && !last.is_ascii_digit() {
                return (Err(float()), length);
            }
        } else if float_suffix_found && last != 'f' {
            return (Err(float()), length);
        }
        if float_suffix_found {
            text.pop();
        }
        if !is_valid_float(&text) {
            return (Err(float()), length);
        }
        return (Ok((Tk::FloatConstant, to_float(&text))), length);
    }
    if uint_suffix_found {
        text.pop();
    }
    if text.is_empty() || !text.chars().all(|c| c.is_ascii_digit()) {
        let message = if uint_suffix_found {
            "Invalid (unsigned integer) numeric constant"
        } else {
            "Invalid (integer) numeric constant"
        };
        return (Err(message), length);
    }
    let tk = if uint_suffix_found {
        Tk::UintConstant
    } else {
        Tk::IntConstant
    };
    (Ok((tk, to_float(&text))), length)
}

/// `String::is_valid_hex_number(true)`.
fn is_valid_hex_number(text: &str) -> bool {
    let body = text
        .strip_prefix(['+', '-'])
        .filter(|_| text.len() != 1)
        .unwrap_or(text);
    match body.strip_prefix("0x") {
        Some(digits) => text.len() >= 3 && digits.chars().all(|c| c.is_ascii_hexdigit()),
        None => false,
    }
}

/// `String::is_valid_float`.
fn is_valid_float(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mut exponent_found, mut period_found, mut sign_found) = (false, false, false);
    let (mut exponent_values_found, mut numbers_found) = (false, false);
    for c in body.chars() {
        if c.is_ascii_digit() {
            if exponent_found {
                exponent_values_found = true;
            } else {
                numbers_found = true;
            }
        } else if numbers_found && !exponent_found && c == 'e' {
            exponent_found = true;
        } else if !period_found && !exponent_found && c == '.' {
            period_found = true;
        } else if (c == '-' || c == '+') && exponent_found && !exponent_values_found && !sign_found
        {
            sign_found = true;
        } else {
            return false;
        }
    }
    numbers_found
}

fn to_float(text: &str) -> f64 {
    let text = if text.ends_with('.') {
        format!("{text}0")
    } else if text.starts_with('.') {
        format!("0{text}")
    } else {
        text.to_string()
    };
    text.parse().unwrap_or(0.0)
}
