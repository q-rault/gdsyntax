//! The parser of Godot's text resource format, translated from
//! `VariantParser` (`core/variant/variant_parser.cpp`), `ResourceLoaderText`
//! (`scene/resources/resource_format_text.cpp`) and `ConfigFile::_parse`
//! (`core/io/config_file.cpp`), Godot 4.8.
//!
//! Godot stops loading a file at its first error, so only that error is
//! kept. Parsing then goes on, without errors, so that the rest of the file
//! is still in the tree: what follows the error up to the next line that
//! starts a tag is kept in an `ERROR` node.

use std::collections::HashSet;

use rowan::GreenNodeBuilder;

use super::ResourceKind as K;
use super::lexer::{self, Tk, Token};

pub(crate) struct Parsed {
    pub green: rowan::GreenNode,
    pub error: Option<(usize, usize, String)>,
}

/// Which file format: a scene or resource (`.tscn`, `.tres`), or a
/// `ConfigFile` (`project.godot`, `.import`, `.cfg`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Resource,
    Config,
}

pub(crate) fn parse(source: &str, format: Format) -> Parsed {
    let mut parser = Parser {
        source,
        pos: 0,
        eof: false,
        builder: GreenNodeBuilder::new(),
        error: None,
        stopped: false,
        format,
        loading: false,
        ext_ids: Ids::default(),
        sub_ids: Ids::default(),
        section_open: false,
        message_override: None,
    };
    parser.file();
    Parsed {
        green: parser.builder.finish(),
        error: parser.error,
    }
}

/// Godot stopped on an error; the parser unwinds to where it can go on.
struct Fail;

type R<T = ()> = Result<T, Fail>;

/// The ids declared by `[ext_resource]` or `[sub_resource]` tags. An id
/// that is not a string or an integer makes the set unreliable, and then
/// references are not checked.
#[derive(Default)]
struct Ids {
    ids: HashSet<String>,
    unreliable: bool,
}

impl Ids {
    fn add(&mut self, id: Option<&Value>) {
        match id.and_then(Value::id) {
            Some(id) => {
                self.ids.insert(id);
            }
            None => self.unreliable = true,
        }
    }

    fn missing(&self, id: &str) -> bool {
        !self.unreliable && !self.ids.contains(id)
    }
}

/// What a value is, as far as the loader needs to know.
#[derive(Debug, Clone)]
enum Value {
    Str(String),
    Int(i64),
    Other,
}

impl Value {
    /// The id Godot makes of a value: `String(variant)`.
    fn id(&self) -> Option<String> {
        match self {
            Value::Str(text) => Some(text.clone()),
            Value::Int(number) => Some(number.to_string()),
            Value::Other => None,
        }
    }
}

/// A parsed tag: its name, the fields Godot read, and where it is.
#[derive(Debug, Default)]
struct Tag {
    name: String,
    fields: Vec<(String, Value)>,
    start: usize,
    end: usize,
}

impl Tag {
    fn field(&self, name: &str) -> Option<&Value> {
        // A later field of the same name replaces an earlier one, as in
        // Godot's HashMap.
        self.fields
            .iter()
            .rev()
            .find(|(field, _)| field == name)
            .map(|(_, value)| value)
    }

    fn has(&self, name: &str) -> bool {
        self.field(name).is_some()
    }
}

/// What `parse_tag_assign_eof` found.
enum Read {
    Tag(Tag),
    /// `key = value`; the key is empty for a line that starts with `=`.
    Assign(String),
    Eof,
}

struct Parser<'s> {
    source: &'s str,
    /// The text before this is in the tree.
    pos: usize,
    /// Godot's stream has read past the end of the file.
    eof: bool,
    builder: GreenNodeBuilder<'static>,
    error: Option<(usize, usize, String)>,
    /// Godot stopped loading the file: no more errors are recorded.
    stopped: bool,
    format: Format,
    /// The loader resolves `ExtResource` and `SubResource` ids: true after
    /// the first two tags, as in `ResourceLoaderText::open`.
    loading: bool,
    ext_ids: Ids,
    sub_ids: Ids,
    section_open: bool,
    /// `ResourceLoaderText::open` replaces any error in the second tag with
    /// "Unexpected end of file".
    message_override: Option<&'static str>,
}

const UNEXPECTED_EOF: &str = "Unexpected end of file";

impl Parser<'_> {
    // ---- Errors ----

    /// Record Godot's error, unless it already stopped, and unwind.
    fn fail(&mut self, start: usize, end: usize, message: impl Into<String>) -> Fail {
        if !self.stopped {
            let message = match self.message_override {
                Some(message) => message.to_string(),
                None => message.into(),
            };
            let (start, end) = self.godot_range(start, end);
            self.error = Some((start, end, message));
            self.stopped = true;
        }
        Fail
    }

    /// Fail on a token Godot read: the error is where its cursor stopped,
    /// so on the token's last line.
    fn fail_at(&mut self, token: &Token, message: impl Into<String>) -> Fail {
        if token.tk == Tk::Eof {
            let end = self.source.len();
            return self.fail(end, end, message);
        }
        self.fail(token.start, token.end, message)
    }

    /// Godot reports the line its cursor is on: the last line of a range
    /// that spans several (a string left open runs to the end of the file,
    /// past its last line break).
    fn godot_range(&self, start: usize, end: usize) -> (usize, usize) {
        let start = start.min(end);
        match self.source[start..end].rfind('\n') {
            Some(newline) => (start + newline + 1, end),
            None => (start, end),
        }
    }

    // ---- Tree ----

    /// Put the trivia before `to` in the tree.
    fn flush_to(&mut self, to: usize) {
        let bytes = self.source.as_bytes();
        while self.pos < to {
            let start = self.pos;
            let (kind, end) = match bytes[start] {
                b'\n' => (K::LINE_BREAK, start + 1),
                b';' => {
                    let mut end = start;
                    while end < to && bytes[end] != b'\n' {
                        end += 1;
                    }
                    (K::COMMENT, end)
                }
                _ => {
                    let mut end = start;
                    while end < to && bytes[end] != b'\n' && bytes[end] != b';' {
                        end += 1;
                    }
                    (K::WHITESPACE, end)
                }
            };
            self.builder.token(kind.into(), &self.source[start..end]);
            self.pos = end;
        }
    }

    fn flush(&mut self) {
        let to = lexer::skip_trivia(self.source, self.pos);
        self.flush_to(to);
    }

    fn start(&mut self, kind: K) {
        self.flush();
        self.builder.start_node(kind.into());
    }

    fn finish(&mut self) {
        self.builder.finish_node();
    }

    fn node<T>(&mut self, kind: K, inner: impl FnOnce(&mut Self) -> R<T>) -> R<T> {
        self.start(kind);
        let result = inner(self);
        self.finish();
        result
    }

    fn peek(&self) -> Token {
        lexer::token(self.source, self.pos)
    }

    /// Read the next token, as `get_token` does, and put it in the tree.
    fn next(&mut self) -> Token {
        let token = self.peek();
        self.flush_to(token.start);
        if token.end > token.start {
            self.builder
                .token(token.kind.into(), &self.source[token.start..token.end]);
            self.pos = token.end;
        }
        if token.hit_eof {
            self.eof = true;
        }
        token
    }

    /// `get_token` where Godot checks its result: a tokenizer error keeps
    /// the tokenizer's message.
    fn next_checked(&mut self) -> R<Token> {
        let token = self.next();
        if token.tk == Tk::Error {
            let message = token.error.unwrap_or("Unknown error getting token");
            return Err(self.fail_at(&token, message));
        }
        Ok(token)
    }

    fn peek_checked(&mut self) -> R<Token> {
        let token = self.peek();
        if token.tk == Tk::Error {
            let token = self.next();
            let message = token.error.unwrap_or("Unknown error getting token");
            return Err(self.fail_at(&token, message));
        }
        Ok(token)
    }

    /// Read a token that must be `tk`.
    fn expect(&mut self, tk: Tk, message: &str) -> R<Token> {
        let token = self.next();
        if token.tk != tk {
            return Err(self.fail_at(&token, message));
        }
        Ok(token)
    }

    fn text(&self, token: &Token) -> &str {
        &self.source[token.start..token.end]
    }

    fn string_value(&self, token: &Token) -> String {
        let quote = if self.source.as_bytes()[token.start] == b'"' {
            token.start
        } else {
            token.start + 1
        };
        lexer::scan_string(self.source, quote)
            .value
            .unwrap_or_default()
    }

    fn token_value(&self, token: &Token) -> Value {
        match token.tk {
            Tk::String | Tk::StringName => Value::Str(self.string_value(token)),
            Tk::Number if token.kind == K::INT => {
                self.text(token).parse().map_or(Value::Other, Value::Int)
            }
            _ => Value::Other,
        }
    }

    /// Godot's `stor_fix`: the identifiers that stand for a number.
    fn is_special_number(&self, token: &Token) -> bool {
        token.tk == Tk::Identifier && matches!(self.text(token), "inf" | "-inf" | "inf_neg" | "nan")
    }

    // ---- The file ----

    fn file(&mut self) {
        self.builder.start_node(K::FILE.into());
        if self.source.starts_with('\u{feff}') {
            let end = '\u{feff}'.len_utf8();
            self.builder
                .token(K::BYTE_ORDER_MARK.into(), &self.source[..end]);
            self.pos = end;
        }
        let _ = match self.format {
            Format::Resource => self.resource_file(),
            Format::Config => self.config_file(),
        };
        self.rest();
        if self.section_open {
            self.finish();
        }
        self.flush_to(self.source.len());
        self.finish();
    }

    /// What is left once Godot stopped: read on for the tree only.
    fn rest(&mut self) {
        self.stopped = true;
        loop {
            match self.assign_or_tag() {
                Ok(Read::Eof) => break,
                Ok(_) => {}
                Err(Fail) => self.recover(),
            }
        }
    }

    /// After an error, keep the text up to the next line that starts a tag
    /// in an `ERROR` node.
    fn recover(&mut self) {
        let source = self.source;
        let mut end = self.pos;
        // The rest of the line the error is on, unless the error ended it.
        if end > 0 && source.as_bytes()[end - 1] != b'\n' {
            end += source[end..]
                .find('\n')
                .map_or(source.len() - end, |i| i + 1);
        }
        while end < source.len() {
            let line = &source[end..];
            if line.trim_start_matches([' ', '\t', '\r']).starts_with('[') {
                break;
            }
            end += line.find('\n').map_or(line.len(), |i| i + 1);
        }
        if end == self.pos {
            return;
        }
        self.builder.start_node(K::ERROR.into());
        while self.pos < end {
            let start = self.pos;
            if source.as_bytes()[start] == b'\n' {
                self.builder.token(K::LINE_BREAK.into(), "\n");
                self.pos += 1;
                continue;
            }
            let stop = source[start..end].find('\n').map_or(end, |i| start + i);
            self.builder
                .token(K::ERROR_TOKEN.into(), &source[start..stop]);
            self.pos = stop;
        }
        self.finish();
        // The text was read without Godot's stream.
        self.eof = self.pos >= source.len();
    }

    // ---- ResourceLoaderText ----

    /// `ResourceLoaderText::open`, then `load`.
    fn resource_file(&mut self) -> R {
        let header = match self.read_tag()? {
            Some(tag) => tag,
            None => {
                let end = self.source.len();
                return Err(self.fail(end, end, UNEXPECTED_EOF));
            }
        };
        if let Some(Value::Int(format)) = header.field("format")
            && *format > 4
        {
            return Err(self.fail(header.start, header.end, "Saved with newer format version"));
        }
        let is_scene = match header.name.as_str() {
            "gd_scene" => true,
            "gd_resource" => {
                if !header.has("type") {
                    return Err(self.fail(
                        header.start,
                        header.end,
                        "Missing 'type' field in 'gd_resource' tag",
                    ));
                }
                false
            }
            name => {
                let message = format!("Unrecognized file type '{name}'");
                return Err(self.fail(header.start, header.end, message));
            }
        };
        self.message_override = Some(UNEXPECTED_EOF);
        let next = self.read_tag();
        self.message_override = None;
        let mut next = match next? {
            Some(tag) => tag,
            None => {
                let end = self.source.len();
                return Err(self.fail(end, end, UNEXPECTED_EOF));
            }
        };
        self.loading = true;

        while next.name == "ext_resource" {
            for (field, message) in [
                ("path", "Missing 'path' in external resource tag"),
                ("type", "Missing 'type' in external resource tag"),
                ("id", "Missing 'id' in external resource tag"),
            ] {
                if !next.has(field) {
                    return Err(self.fail(next.start, next.end, message));
                }
            }
            self.ext_ids.add(next.field("id"));
            next = self.read_tag_or_eof()?;
        }

        while next.name == "sub_resource" {
            for (field, message) in [
                ("type", "Missing 'type' in external resource tag"),
                ("id", "Missing 'id' in external resource tag"),
            ] {
                if !next.has(field) {
                    return Err(self.fail(next.start, next.end, message));
                }
            }
            self.sub_ids.add(next.field("id"));
            next = loop {
                match self.assign_or_tag()? {
                    Read::Tag(tag) => break tag,
                    Read::Assign(_) => {}
                    Read::Eof => {
                        let end = self.source.len();
                        return Err(self.fail(end, end, UNEXPECTED_EOF));
                    }
                }
            };
        }

        if next.name == "resource" {
            if is_scene {
                return Err(self.fail(
                    next.start,
                    next.end,
                    "Unexpected 'resource' tag in a scene file",
                ));
            }
            const EXTRA: &str = "Extra tag found when parsing main resource file";
            loop {
                let start = lexer::skip_trivia(self.source, self.pos);
                match self.assign_or_tag()? {
                    Read::Eof => return Ok(()),
                    // The loader's tag still says `resource`.
                    Read::Assign(key) if key.is_empty() => {
                        return Err(self.fail(start, self.pos, EXTRA));
                    }
                    Read::Assign(_) => {}
                    Read::Tag(tag) => return Err(self.fail(tag.start, tag.end, EXTRA)),
                }
            }
        }

        if next.name != "node" {
            let message = format!("Unknown tag '{}' in file", next.name);
            return Err(self.fail(next.start, next.end, message));
        }
        if !is_scene {
            return Err(self.fail(
                next.start,
                next.end,
                "Unexpected 'node' tag in a resource file",
            ));
        }
        // `_parse_node_tag`.
        loop {
            match next.name.as_str() {
                "node" => {
                    // Godot 4.8 and newer.
                    if !next.has("name") {
                        return Err(self.fail(
                            next.start,
                            next.end,
                            "Missing 'name' field from node tag",
                        ));
                    }
                    next = loop {
                        match self.assign_or_tag()? {
                            Read::Tag(tag) => break tag,
                            Read::Assign(_) => {}
                            Read::Eof => return Ok(()),
                        }
                    };
                }
                "connection" => {
                    for field in ["from", "to", "signal", "method"] {
                        if !next.has(field) {
                            let message = format!("Missing '{field}' field from connection tag");
                            return Err(self.fail(next.start, next.end, message));
                        }
                    }
                    match self.read_tag()? {
                        Some(tag) => next = tag,
                        None => return Ok(()),
                    }
                }
                "editable" => {
                    if !next.has("path") {
                        return Err(self.fail(
                            next.start,
                            next.end,
                            "Missing 'path' field from editable tag",
                        ));
                    }
                    match self.read_tag()? {
                        Some(tag) => next = tag,
                        None => return Ok(()),
                    }
                }
                name => {
                    let message = format!("Unknown tag '{name}' in file");
                    return Err(self.fail(next.start, next.end, message));
                }
            }
        }
    }

    /// `parse_tag` where the end of the file is an error.
    fn read_tag_or_eof(&mut self) -> R<Tag> {
        match self.read_tag()? {
            Some(tag) => Ok(tag),
            None => {
                let end = self.source.len();
                Err(self.fail(end, end, UNEXPECTED_EOF))
            }
        }
    }

    // ---- ConfigFile ----

    fn config_file(&mut self) -> R {
        loop {
            if let Read::Eof = self.assign_or_tag()? {
                return Ok(());
            }
        }
    }

    // ---- VariantParser: tags ----

    /// `VariantParser::parse_tag`: the next token must open a tag. `None` at
    /// the end of the file.
    fn read_tag(&mut self) -> R<Option<Tag>> {
        let token = self.peek();
        match token.tk {
            Tk::Eof => {
                self.eof = true;
                Ok(None)
            }
            Tk::BracketOpen => self.tag().map(Some),
            _ => {
                let token = self.next();
                Err(self.fail_at(&token, "Expected '['"))
            }
        }
    }

    /// A tag, from its `[`, in a new section.
    fn tag(&mut self) -> R<Tag> {
        if self.section_open {
            self.finish();
        }
        self.flush();
        self.builder.start_node(K::SECTION.into());
        self.section_open = true;
        let start = self.pos;
        let result = self.node(K::HEADER, |p| match p.format {
            Format::Resource => p.tag_fields(),
            Format::Config => p.simple_tag(),
        });
        let end = self.pos;
        result.map(|tag| Tag { start, end, ..tag })
    }

    /// `_parse_tag`: `[name field=value ...]`.
    fn tag_fields(&mut self) -> R<Tag> {
        self.next(); // [
        let token = self.expect(Tk::Identifier, "Expected identifier (tag name)")?;
        let mut tag = Tag {
            name: self.text(&token).to_string(),
            ..Tag::default()
        };
        let mut parsing_tag = true;
        loop {
            if self.eof {
                let end = self.source.len();
                let message = format!("Unexpected EOF while parsing tag '{}'", tag.name);
                return Err(self.fail(end, end, message));
            }
            let token = self.peek();
            if token.tk == Tk::BracketClose {
                self.next();
                return Ok(tag);
            }
            if parsing_tag && matches!(token.tk, Tk::Period | Tk::Colon) {
                // `[someprop.Android]`: the tag name goes on.
                self.next();
                tag.name.push_str(self.text(&token));
                let token = self.expect(Tk::Identifier, "Expected identifier")?;
                tag.name.push_str(self.text(&token));
                continue;
            }
            parsing_tag = false;
            let field = self.node(K::FIELD, |p| {
                let token = p.expect(Tk::Identifier, "Expected identifier")?;
                let name = p.text(&token).to_string();
                p.expect(Tk::Equal, "Expected '=' after identifier")?;
                let value = p.value()?;
                Ok((name, value))
            })?;
            tag.fields.push(field);
        }
    }

    /// A `ConfigFile` section: `[anything]`, read raw up to a `]` that is
    /// not escaped.
    fn simple_tag(&mut self) -> R<Tag> {
        self.next(); // [
        let bytes = self.source.as_bytes();
        let start = self.pos;
        let mut end = start;
        let mut escaping = false;
        loop {
            let Some(&byte) = bytes.get(end) else {
                if end > start {
                    self.builder
                        .token(K::SECTION_NAME.into(), &self.source[start..end]);
                    self.pos = end;
                }
                self.eof = true;
                return Err(self.fail(end, end, "Unexpected EOF while parsing simple tag"));
            };
            if byte == b']' && !escaping {
                break;
            }
            escaping = byte == b'\\' && !escaping;
            end += 1;
        }
        let raw = &self.source[start..end];
        if end > start {
            self.builder.token(K::SECTION_NAME.into(), raw);
        }
        self.builder.token(K::R_BRACKET.into(), "]");
        self.pos = end + 1;
        Ok(Tag {
            name: raw.trim().replace("\\]", "]"),
            ..Tag::default()
        })
    }

    /// `parse_tag_assign_eof`: a tag, a `key = value` line, or the end.
    fn assign_or_tag(&mut self) -> R<Read> {
        let source = self.source;
        let at = lexer::skip_trivia(source, self.pos);
        if at >= source.len() {
            self.eof = true;
            return Ok(Read::Eof);
        }
        if source.as_bytes()[at] == b'[' {
            return self.tag().map(Read::Tag);
        }
        self.start(K::PROPERTY);
        let result = self.property();
        self.finish();
        result
    }

    /// A property, from the first character of its key. Godot reads the key
    /// one character at a time: whitespace and comments are dropped, a
    /// quoted part replaces what came before it, and anything else is kept.
    fn property(&mut self) -> R<Read> {
        let source = self.source;
        let bytes = source.as_bytes();
        let mut key = String::new();
        loop {
            self.flush();
            let at = self.pos;
            let Some(&byte) = bytes.get(at) else {
                self.eof = true;
                return Ok(Read::Eof);
            };
            match byte {
                b'=' => {
                    self.next();
                    self.value()?;
                    return Ok(Read::Assign(key));
                }
                b'"' => {
                    let token = self.next_checked()?;
                    key = self.string_value(&token);
                }
                _ => {
                    let mut end = at;
                    while end < bytes.len()
                        && !matches!(bytes[end], b'=' | b'"' | b';')
                        && bytes[end] > b' '
                    {
                        end += 1;
                    }
                    // A character past ASCII is a few bytes, all kept.
                    while !source.is_char_boundary(end) {
                        end += 1;
                    }
                    key.push_str(&source[at..end]);
                    self.builder.token(K::KEY.into(), &source[at..end]);
                    self.pos = end;
                }
            }
        }
    }

    // ---- VariantParser: values ----

    /// `parse_value`, on the next token.
    fn value(&mut self) -> R<Value> {
        let token = self.peek();
        match token.tk {
            Tk::CurlyOpen => self.node(K::DICTIONARY, |p| {
                p.next();
                p.dictionary_items()?;
                Ok(Value::Other)
            }),
            Tk::BracketOpen => self.node(K::ARRAY, |p| {
                p.next();
                p.array_items()?;
                Ok(Value::Other)
            }),
            Tk::Number | Tk::String | Tk::StringName | Tk::Color => self.node(K::LITERAL, |p| {
                let token = p.next();
                Ok(p.token_value(&token))
            }),
            Tk::Identifier => {
                let id = self.text(&token).to_string();
                match id.as_str() {
                    "true" | "false" | "null" | "nil" | "inf" | "-inf" | "inf_neg" | "nan" => self
                        .node(K::LITERAL, |p| {
                            p.next();
                            Ok(Value::Other)
                        }),
                    _ => self.node(K::CONSTRUCTOR, |p| {
                        p.next();
                        p.constructor(&id, &token)?;
                        Ok(Value::Other)
                    }),
                }
            }
            _ => {
                let token = self.next();
                let message = format!("Expected value, got '{}'", token.tk.name());
                Err(self.fail_at(&token, message))
            }
        }
    }

    /// The rest of a constructor, after its name.
    fn constructor(&mut self, id: &str, name: &Token) -> R {
        let count = match id {
            "Vector2" | "Vector2i" => Some(2),
            "Vector3" | "Vector3i" => Some(3),
            "Rect2" | "Rect2i" | "Vector4" | "Vector4i" | "Plane" | "Quaternion" | "Quat"
            | "Color" => Some(4),
            "Transform2D" | "Matrix32" | "AABB" | "Rect3" => Some(6),
            "Basis" | "Matrix3" => Some(9),
            "Transform3D" | "Transform" => Some(12),
            "Projection" => Some(16),
            _ => None,
        };
        if count.is_some() {
            return self.numbers(count);
        }
        match id {
            "PackedInt32Array" | "PackedIntArray" | "PoolIntArray" | "IntArray"
            | "PackedInt64Array" | "PackedFloat32Array" | "PackedRealArray" | "PoolRealArray"
            | "FloatArray" | "PackedFloat64Array" | "PackedVector2Array" | "PoolVector2Array"
            | "Vector2Array" | "PackedVector3Array" | "PoolVector3Array" | "Vector3Array"
            | "PackedVector4Array" | "PoolVector4Array" | "Vector4Array" | "PackedColorArray"
            | "PoolColorArray" | "ColorArray" => self.numbers(None),
            "PackedByteArray" | "PoolByteArray" | "ByteArray" => self.byte_array(),
            "PackedStringArray" | "PoolStringArray" | "StringArray" => self.string_array(),
            "NodePath" => {
                self.expect(Tk::ParenOpen, "Expected '('")?;
                self.literal_expect(Tk::String, "Expected string as argument for NodePath()")?;
                self.expect(Tk::ParenClose, "Expected ')'")?;
                Ok(())
            }
            "RID" => {
                self.expect(Tk::ParenOpen, "Expected '('")?;
                let token = self.peek();
                match token.tk {
                    Tk::ParenClose => {
                        self.next();
                        Ok(())
                    }
                    Tk::Number => {
                        self.node(K::LITERAL, |p| {
                            p.next();
                            Ok(())
                        })?;
                        self.expect(Tk::ParenClose, "Expected ')'")?;
                        Ok(())
                    }
                    _ => {
                        let token = self.next();
                        Err(self.fail_at(&token, "Expected number as argument or ')'"))
                    }
                }
            }
            "Signal" | "Callable" => {
                self.expect(Tk::ParenOpen, "Expected '('")?;
                self.expect(Tk::ParenClose, "Expected ')'")?;
                Ok(())
            }
            "Object" => self.object(),
            "Resource" | "SubResource" | "ExtResource" => self.resource_reference(id),
            "Dictionary" => self.typed_dictionary(),
            "Array" => self.typed_array(),
            _ => Err(self.fail_at(name, format!("Unexpected identifier '{id}'"))),
        }
    }

    /// A token that must be `tk`, as a `LITERAL`.
    fn literal_expect(&mut self, tk: Tk, message: &str) -> R<Token> {
        if self.peek().tk == tk {
            self.node(K::LITERAL, |p| Ok(p.next()))
        } else {
            let token = self.next();
            Err(self.fail_at(&token, message))
        }
    }

    /// `_parse_construct`: `(n, n, ...)`, with `count` numbers if given.
    fn numbers(&mut self, count: Option<usize>) -> R {
        self.expect(Tk::ParenOpen, "Expected '(' in constructor")?;
        let mut first = true;
        let mut found = 0;
        let close = loop {
            if !first {
                let token = self.next();
                match token.tk {
                    Tk::Comma => {}
                    Tk::ParenClose => break token,
                    _ => return Err(self.fail_at(&token, "Expected ',' or ')' in constructor")),
                }
            }
            let token = self.peek();
            if first && token.tk == Tk::ParenClose {
                break self.next();
            }
            if token.tk != Tk::Number && !self.is_special_number(&token) {
                let token = self.next();
                return Err(self.fail_at(&token, "Expected float in constructor"));
            }
            self.node(K::LITERAL, |p| {
                p.next();
                Ok(())
            })?;
            found += 1;
            first = false;
        };
        match count {
            Some(count) if count != found => Err(self.fail_at(
                &close,
                format!("Expected {count} arguments for constructor"),
            )),
            _ => Ok(()),
        }
    }

    /// `_parse_byte_array`: base64 in a string, or numbers.
    fn byte_array(&mut self) -> R {
        self.expect(Tk::ParenOpen, "Expected '(' in constructor")?;
        let token = self.peek();
        match token.tk {
            Tk::String => {
                // Godot also checks the base64; that is not done here.
                self.node(K::LITERAL, |p| {
                    p.next();
                    Ok(())
                })?;
                self.expect(Tk::ParenClose, "Expected ')' in constructor")?;
                Ok(())
            }
            Tk::Number | Tk::Identifier => loop {
                let token = self.peek();
                if token.tk != Tk::Number && !self.is_special_number(&token) {
                    let token = self.next();
                    return Err(self.fail_at(&token, "Expected number in constructor"));
                }
                self.node(K::LITERAL, |p| {
                    p.next();
                    Ok(())
                })?;
                let token = self.next();
                match token.tk {
                    Tk::Comma => {}
                    Tk::ParenClose => return Ok(()),
                    _ => return Err(self.fail_at(&token, "Expected ',' or ')' in constructor")),
                }
            },
            Tk::ParenClose => {
                self.next();
                Ok(())
            }
            _ => {
                let token = self.next();
                Err(self.fail_at(
                    &token,
                    "Expected base64 string, or list of numbers in constructor",
                ))
            }
        }
    }

    fn string_array(&mut self) -> R {
        self.expect(Tk::ParenOpen, "Expected '('")?;
        let mut first = true;
        loop {
            if !first {
                let token = self.next();
                match token.tk {
                    Tk::Comma => {}
                    Tk::ParenClose => return Ok(()),
                    _ => return Err(self.fail_at(&token, "Expected ',' or ')'")),
                }
            }
            if self.peek().tk == Tk::ParenClose {
                self.next();
                return Ok(());
            }
            self.literal_expect(Tk::String, "Expected string")?;
            first = false;
        }
    }

    /// `Object(Type, "property": value, ...)`.
    fn object(&mut self) -> R {
        self.expect(Tk::ParenOpen, "Expected '('")?;
        // Godot also checks that it can create the type; that is not done
        // here.
        self.node(K::TYPE, |p| {
            p.expect(Tk::Identifier, "Expected identifier with type of object")
        })?;
        self.expect(Tk::Comma, "Expected ',' after object type")?;
        let mut need_comma = false;
        loop {
            if self.eof {
                let end = self.source.len();
                return Err(self.fail(end, end, "Unexpected EOF while parsing Object()"));
            }
            let token = self.peek_checked()?;
            if token.tk == Tk::ParenClose {
                self.next();
                return Ok(());
            }
            if need_comma {
                let token = self.next();
                if token.tk != Tk::Comma {
                    return Err(self.fail_at(&token, "Expected '}' or ','"));
                }
                need_comma = false;
                continue;
            }
            self.node(K::ENTRY, |p| {
                p.literal_expect(Tk::String, "Expected property name as string")?;
                let token = p.next_checked()?;
                if token.tk != Tk::Colon {
                    return Err(p.fail_at(&token, "Expected ':'"));
                }
                p.peek_checked()?;
                p.value()?;
                Ok(())
            })?;
            need_comma = true;
        }
    }

    /// `Resource(...)`, `ExtResource(...)` and `SubResource(...)`.
    fn resource_reference(&mut self, id: &str) -> R {
        self.expect(Tk::ParenOpen, "Expected '('")?;
        if self.loading && id == "ExtResource" {
            let token = self.reference_id(
                "Expected number (old style sub-resource index) or String (ext-resource ID)",
            )?;
            if let Some(id) = self.token_value(&token).id()
                && self.ext_ids.missing(&id)
            {
                return Err(
                    self.fail_at(&token, format!("Can't load cached ext-resource id: {id}"))
                );
            }
            self.expect(Tk::ParenClose, "Expected ')'")?;
            return Ok(());
        }
        if self.loading && id == "SubResource" {
            let token =
                self.reference_id("Expected number (old style sub-resource index) or string")?;
            if let Some(id) = self.token_value(&token).id()
                && self.sub_ids.missing(&id)
            {
                // Godot fails a condition here and prints no message.
                return Err(self.fail_at(&token, format!("Unknown sub-resource id: {id}")));
            }
            self.expect(Tk::ParenClose, "Expected ')'")?;
            return Ok(());
        }
        // A path, and maybe a uid, which Godot then loads.
        let token =
            self.literal_expect(Tk::String, "Expected string as argument for Resource()")?;
        let first = self.string_value(&token);
        let first_is_uid = first.starts_with("uid://");
        if self.peek().tk == Tk::Comma {
            self.next();
            let token = self.literal_expect(Tk::String, "Expected string in Resource reference")?;
            match (
                first_is_uid,
                self.string_value(&token).starts_with("uid://"),
            ) {
                (true, true) => {
                    return Err(self.fail_at(&token, "Two uid:// paths in one Resource reference"));
                }
                (false, false) => {
                    return Err(self.fail_at(&token, "Two non-uid paths in one Resource reference"));
                }
                _ => {}
            }
        }
        self.expect(Tk::ParenClose, "Expected ')'")?;
        Ok(())
    }

    fn reference_id(&mut self, message: &str) -> R<Token> {
        let token = self.peek();
        if matches!(token.tk, Tk::Number | Tk::String) {
            self.node(K::LITERAL, |p| Ok(p.next()))
        } else {
            let token = self.next();
            Err(self.fail_at(&token, message))
        }
    }

    /// The type of a typed container: a type name, or a resource. A bare
    /// `Resource` is a type name when `closer` follows it.
    fn container_type(&mut self, message: &str, closer: Tk) -> R {
        self.node(K::TYPE, |p| {
            let token = p.peek();
            if token.tk != Tk::Identifier {
                let token = p.next();
                return Err(p.fail_at(&token, message));
            }
            let id = p.text(&token).to_string();
            if !matches!(id.as_str(), "Resource" | "SubResource" | "ExtResource") {
                p.next();
                return Ok(());
            }
            let after = lexer::token(p.source, token.end);
            if id == "Resource" && after.tk == closer {
                p.next();
                return Ok(());
            }
            p.value()?;
            Ok(())
        })
    }

    /// `Dictionary[Key, Value]({...})`.
    fn typed_dictionary(&mut self) -> R {
        self.expect(Tk::BracketOpen, "Expected '['")?;
        self.container_type("Expected type identifier for key", Tk::Comma)?;
        self.expect(Tk::Comma, "Expected ',' after key type")?;
        self.container_type("Expected type identifier for value", Tk::BracketClose)?;
        self.expect(Tk::BracketClose, "Expected ']'")?;
        self.expect(Tk::ParenOpen, "Expected '('")?;
        if self.peek().tk != Tk::CurlyOpen {
            let token = self.next();
            return Err(self.fail_at(&token, "Expected '{'"));
        }
        self.node(K::DICTIONARY, |p| {
            p.next();
            p.dictionary_items()
        })?;
        self.expect(Tk::ParenClose, "Expected ')'")?;
        Ok(())
    }

    /// `Array[Type]([...])`.
    fn typed_array(&mut self) -> R {
        self.expect(Tk::BracketOpen, "Expected '['")?;
        self.container_type("Expected type identifier", Tk::BracketClose)?;
        self.expect(Tk::BracketClose, "Expected ']'")?;
        self.expect(Tk::ParenOpen, "Expected '('")?;
        if self.peek().tk != Tk::BracketOpen {
            let token = self.next();
            return Err(self.fail_at(&token, "Expected '['"));
        }
        self.node(K::ARRAY, |p| {
            p.next();
            p.array_items()
        })?;
        self.expect(Tk::ParenClose, "Expected ')'")?;
        Ok(())
    }

    /// `_parse_array`, after the `[`.
    fn array_items(&mut self) -> R {
        let mut need_comma = false;
        loop {
            if self.eof {
                let end = self.source.len();
                return Err(self.fail(end, end, "Unexpected EOF while parsing array"));
            }
            let token = self.peek_checked()?;
            if token.tk == Tk::BracketClose {
                self.next();
                return Ok(());
            }
            if need_comma {
                let token = self.next();
                if token.tk != Tk::Comma {
                    return Err(self.fail_at(&token, "Expected ','"));
                }
                need_comma = false;
                continue;
            }
            self.value()?;
            need_comma = true;
        }
    }

    /// `_parse_dictionary`, after the `{`.
    fn dictionary_items(&mut self) -> R {
        let mut need_comma = false;
        loop {
            if self.eof {
                let end = self.source.len();
                return Err(self.fail(end, end, "Unexpected EOF while parsing dictionary"));
            }
            let token = self.peek_checked()?;
            if token.tk == Tk::CurlyClose {
                self.next();
                return Ok(());
            }
            if need_comma {
                let token = self.next();
                if token.tk != Tk::Comma {
                    return Err(self.fail_at(&token, "Expected '}' or ','"));
                }
                need_comma = false;
                continue;
            }
            self.node(K::ENTRY, |p| {
                p.value()?;
                let token = p.next_checked()?;
                if token.tk != Tk::Colon {
                    return Err(p.fail_at(&token, "Expected ':'"));
                }
                p.peek_checked()?;
                p.value()?;
                Ok(())
            })?;
            need_comma = true;
        }
    }
}
