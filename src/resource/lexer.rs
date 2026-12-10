//! The tokens of Godot's text resource format: a translation of
//! `VariantParser::get_token` (Godot 4.8, `core/variant/variant_parser.cpp`).
//!
//! Godot reads the file one character at a time and keeps one character of
//! lookahead. Two of its quirks show in the errors, so the lexer reports
//! them: a token that had to read past the end of the file to end (`3` as
//! the last byte) leaves the stream at its end ([`Token::hit_eof`]), and a
//! color (`#fff`) that runs into the end of the file is the end of the file.

use super::ResourceKind as K;

/// Godot's `VariantParser::TokenType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tk {
    CurlyOpen,
    CurlyClose,
    BracketOpen,
    BracketClose,
    ParenOpen,
    ParenClose,
    Identifier,
    String,
    StringName,
    Number,
    Color,
    Colon,
    Comma,
    Period,
    Equal,
    Eof,
    Error,
}

impl Tk {
    /// Godot's `tk_name`, used in "Expected value, got '...'".
    pub(crate) fn name(self) -> &'static str {
        match self {
            Tk::CurlyOpen => "'{'",
            Tk::CurlyClose => "'}'",
            Tk::BracketOpen => "'['",
            Tk::BracketClose => "']'",
            Tk::ParenOpen => "'('",
            Tk::ParenClose => "')'",
            Tk::Identifier => "identifier",
            Tk::String => "string",
            Tk::StringName => "string_name",
            Tk::Number => "number",
            Tk::Color => "color",
            Tk::Colon => "':'",
            Tk::Comma => "','",
            Tk::Period => "'.'",
            Tk::Equal => "'='",
            Tk::Eof => "EOF",
            Tk::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub tk: Tk,
    /// The kind the token has in the tree.
    pub kind: K,
    pub start: usize,
    pub end: usize,
    /// Reading the token read past the end of the file: Godot's stream is
    /// then at its end (`is_eof()`).
    pub hit_eof: bool,
    /// The tokenizer's message, for `Tk::Error`.
    pub error: Option<&'static str>,
}

/// Where the trivia starting at `at` ends: whitespace, line breaks and `;`
/// comments, the text `get_token` skips.
pub(crate) fn skip_trivia(source: &str, mut at: usize) -> usize {
    let bytes = source.as_bytes();
    while at < bytes.len() {
        match bytes[at] {
            b';' => {
                while at < bytes.len() && bytes[at] != b'\n' {
                    at += 1;
                }
            }
            byte if byte <= b' ' => at += 1,
            _ => break,
        }
    }
    at
}

/// The next token at or after `at`.
pub(crate) fn token(source: &str, at: usize) -> Token {
    let start = skip_trivia(source, at);
    let bytes = source.as_bytes();
    let make = |tk, kind, end, hit_eof| Token {
        tk,
        kind,
        start,
        end,
        hit_eof,
        error: None,
    };
    let Some(&byte) = bytes.get(start) else {
        return make(Tk::Eof, K::ERROR_TOKEN, start, true);
    };
    match byte {
        b'{' => make(Tk::CurlyOpen, K::L_BRACE, start + 1, false),
        b'}' => make(Tk::CurlyClose, K::R_BRACE, start + 1, false),
        b'[' => make(Tk::BracketOpen, K::L_BRACKET, start + 1, false),
        b']' => make(Tk::BracketClose, K::R_BRACKET, start + 1, false),
        b'(' => make(Tk::ParenOpen, K::L_PAREN, start + 1, false),
        b')' => make(Tk::ParenClose, K::R_PAREN, start + 1, false),
        b':' => make(Tk::Colon, K::COLON, start + 1, false),
        b',' => make(Tk::Comma, K::COMMA, start + 1, false),
        b'.' => make(Tk::Period, K::PERIOD, start + 1, false),
        b'=' => make(Tk::Equal, K::EQUAL, start + 1, false),
        b'#' => {
            let mut end = start + 1;
            while end < bytes.len() && bytes[end].is_ascii_hexdigit() {
                end += 1;
            }
            if end == bytes.len() {
                // Godot returns the end of the file, not the color.
                make(Tk::Eof, K::COLOR, end, true)
            } else {
                make(Tk::Color, K::COLOR, end, false)
            }
        }
        b'&' | b'@' => {
            if bytes.get(start + 1) == Some(&b'"') {
                string(source, start, start + 1, true)
            } else {
                // Godot read the character after the `&`.
                let end = consumed_end(source, start + 1);
                Token {
                    error: Some("Expected '\"' after '&'"),
                    ..make(Tk::Error, K::ERROR_TOKEN, end, start + 1 >= bytes.len())
                }
            }
        }
        b'"' => string(source, start, start, false),
        _ => {
            let mut first = start;
            if byte == b'-' {
                first += 1;
            }
            match bytes.get(first) {
                Some(b'0'..=b'9') => number(source, start, first),
                Some(&c) if c.is_ascii_alphabetic() || c == b'_' => {
                    let mut end = first + 1;
                    while end < bytes.len()
                        && (bytes[end].is_ascii_alphanumeric() || bytes[end] == b'_')
                    {
                        end += 1;
                    }
                    make(Tk::Identifier, K::IDENTIFIER, end, end == bytes.len())
                }
                _ => {
                    // After a `-`, Godot read the next character too.
                    let end = if first > start {
                        consumed_end(source, first)
                    } else {
                        next_char_end(source, start)
                    };
                    Token {
                        error: Some("Unexpected character"),
                        ..make(Tk::Error, K::ERROR_TOKEN, end, first >= bytes.len())
                    }
                }
            }
        }
    }
}

/// The end of a character Godot read after an error's first one. A line
/// break read that way is not counted as one by Godot, so it stays out of
/// the token, as a line break of its own.
fn consumed_end(source: &str, at: usize) -> usize {
    if source.as_bytes().get(at) == Some(&b'\n') {
        at
    } else {
        next_char_end(source, at)
    }
}

fn next_char_end(source: &str, at: usize) -> usize {
    source[at.min(source.len())..]
        .chars()
        .next()
        .map_or(source.len(), |c| at + c.len_utf8())
}

/// A number, read as Godot's state machine does: digits, then an optional
/// `.` and digits, then an optional exponent with one sign.
fn number(source: &str, start: usize, first: usize) -> Token {
    let bytes = source.as_bytes();
    #[derive(PartialEq)]
    enum Reading {
        Int,
        Dec,
        Exp,
    }
    let mut reading = Reading::Int;
    let mut is_float = false;
    let mut exp_sign = false;
    let mut exp_beg = false;
    let mut end = first;
    while let Some(&c) = bytes.get(end) {
        let more = match reading {
            Reading::Int => {
                if c.is_ascii_digit() {
                    true
                } else if c == b'.' {
                    reading = Reading::Dec;
                    is_float = true;
                    true
                } else if c == b'e' || c == b'E' {
                    reading = Reading::Exp;
                    is_float = true;
                    true
                } else {
                    false
                }
            }
            Reading::Dec => {
                if c.is_ascii_digit() {
                    true
                } else if c == b'e' || c == b'E' {
                    reading = Reading::Exp;
                    true
                } else {
                    false
                }
            }
            Reading::Exp => {
                if c.is_ascii_digit() {
                    exp_beg = true;
                    true
                } else if (c == b'-' || c == b'+') && !exp_sign && !exp_beg {
                    exp_sign = true;
                    true
                } else {
                    false
                }
            }
        };
        if !more {
            break;
        }
        end += 1;
    }
    Token {
        tk: Tk::Number,
        kind: if is_float { K::FLOAT } else { K::INT },
        start,
        end,
        hit_eof: end == bytes.len(),
        error: None,
    }
}

/// A string from its opening quote at `quote`; `start` is where the token
/// starts (the `&` of a StringName).
fn string(source: &str, start: usize, quote: usize, string_name: bool) -> Token {
    let scan = scan_string(source, quote);
    let kind = if string_name {
        K::STRING_NAME
    } else {
        K::STRING
    };
    match scan.value {
        Ok(_) => Token {
            tk: if string_name {
                Tk::StringName
            } else {
                Tk::String
            },
            kind,
            start,
            end: scan.end,
            hit_eof: false,
            error: None,
        },
        Err(message) => Token {
            tk: Tk::Error,
            kind,
            start,
            end: scan.end,
            hit_eof: scan.end == source.len(),
            error: Some(message),
        },
    }
}

pub(crate) struct StringScan {
    /// Just past the closing quote, or where Godot stopped on an error.
    pub end: usize,
    pub value: Result<String, &'static str>,
}

/// Read the string whose opening quote is at `quote`, decoding escapes as
/// Godot does.
pub(crate) fn scan_string(source: &str, quote: usize) -> StringScan {
    const UNTERMINATED: &str = "Unterminated string";
    const LEAD: &str = "Invalid UTF-16 sequence in string, unpaired lead surrogate";
    const TRAIL: &str = "Invalid UTF-16 sequence in string, unpaired trail surrogate";
    let bytes = source.as_bytes();
    let fail = |end, message| StringScan {
        end,
        value: Err(message),
    };
    let mut value = String::new();
    let mut prev: u32 = 0;
    let mut i = quote + 1;
    loop {
        let Some(ch) = source[i.min(source.len())..].chars().next() else {
            return fail(source.len(), UNTERMINATED);
        };
        i += ch.len_utf8();
        if ch == '"' {
            break;
        }
        if ch != '\\' {
            if prev != 0 {
                return fail(i, LEAD);
            }
            value.push(ch);
            continue;
        }
        let Some(next) = source[i.min(source.len())..].chars().next() else {
            return fail(source.len(), UNTERMINATED);
        };
        i += next.len_utf8();
        let mut res: u32 = match next {
            'b' => 8,
            't' => 9,
            'n' => 10,
            'f' => 12,
            'r' => 13,
            'u' | 'U' => 0,
            other => other as u32,
        };
        if next == 'u' || next == 'U' {
            let digits = if next == 'U' { 6 } else { 4 };
            for _ in 0..digits {
                let Some(&c) = bytes.get(i) else {
                    return fail(source.len(), UNTERMINATED);
                };
                if !c.is_ascii_hexdigit() {
                    return fail(next_char_end(source, i), "Malformed hex constant in string");
                }
                i += 1;
                res = (res << 4) | (c as char).to_digit(16).unwrap_or(0);
            }
        }
        if res & 0xffff_fc00 == 0xd800 {
            if prev == 0 {
                prev = res;
                continue;
            }
            return fail(i, LEAD);
        } else if res & 0xffff_fc00 == 0xdc00 {
            if prev == 0 {
                return fail(i, TRAIL);
            }
            res = (prev << 10) + res - ((0xd800 << 10) + 0xdc00 - 0x10000);
            prev = 0;
        }
        if prev != 0 {
            return fail(i, LEAD);
        }
        value.push(char::from_u32(res).unwrap_or(char::REPLACEMENT_CHARACTER));
    }
    if prev != 0 {
        return fail(i, LEAD);
    }
    StringScan {
        end: i,
        value: Ok(value),
    }
}
