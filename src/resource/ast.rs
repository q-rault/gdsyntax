//! Typed access to a resource tree. Every accessor returns an `Option` or
//! an empty list when the tree has errors where it looks.

use super::lexer::scan_string;
use super::{ResourceKind as K, SyntaxNode, SyntaxToken};

/// A typed view of a node of a resource tree.
pub trait AstNode: Sized {
    fn can_cast(kind: K) -> bool;
    fn cast(node: SyntaxNode) -> Option<Self>;
    fn syntax(&self) -> &SyntaxNode;
}

macro_rules! ast_node {
    ($(#[$doc:meta])* $name:ident, $($kind:ident)|+) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(SyntaxNode);

        impl AstNode for $name {
            fn can_cast(kind: K) -> bool {
                matches!(kind, $(K::$kind)|+)
            }

            fn cast(node: SyntaxNode) -> Option<Self> {
                Self::can_cast(node.kind()).then(|| $name(node))
            }

            fn syntax(&self) -> &SyntaxNode {
                &self.0
            }
        }
    };
}

ast_node!(
    /// The whole file.
    File,
    FILE
);
ast_node!(
    /// A tag and the properties after it.
    Section,
    SECTION
);
ast_node!(
    /// `[name field=value ...]`, or `[section]` in a config file.
    Header,
    HEADER
);
ast_node!(
    /// `field=value` in a header.
    Field,
    FIELD
);
ast_node!(
    /// `key = value`.
    Property,
    PROPERTY
);
ast_node!(
    /// A value: a literal, a constructor, an array or a dictionary.
    Value,
    LITERAL | CONSTRUCTOR | ARRAY | DICTIONARY
);
ast_node!(
    /// `key: value` in a dictionary or an `Object(...)`.
    Entry,
    ENTRY
);

fn children<N: AstNode>(node: &SyntaxNode) -> impl Iterator<Item = N> + use<N> {
    node.children().filter_map(N::cast)
}

fn tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> + use<> {
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
}

impl File {
    pub fn sections(&self) -> impl Iterator<Item = Section> + use<> {
        children(&self.0)
    }

    /// The first section with this name.
    pub fn section(&self, name: &str) -> Option<Section> {
        self.sections()
            .find(|section| section.name().as_deref() == Some(name))
    }

    /// Properties before the first section: in a config file, the keys
    /// outside any section.
    pub fn properties(&self) -> impl Iterator<Item = Property> + use<> {
        children(&self.0)
    }

    /// The file's first tag: `[gd_scene ...]` or `[gd_resource ...]`.
    pub fn header(&self) -> Option<Header> {
        self.sections().next()?.header()
    }
}

impl Section {
    pub fn header(&self) -> Option<Header> {
        children(&self.0).next()
    }

    /// The tag's name: `node`, `ext_resource`, `application`...
    pub fn name(&self) -> Option<String> {
        self.header()?.name()
    }

    /// A field of the tag; the last one if it is written twice, as Godot
    /// keeps it.
    pub fn field(&self, name: &str) -> Option<Value> {
        self.header()?.field(name)
    }

    /// A field of the tag that is a string or a StringName.
    pub fn field_str(&self, name: &str) -> Option<String> {
        self.field(name)?.as_str()
    }

    pub fn properties(&self) -> impl Iterator<Item = Property> + use<> {
        children(&self.0)
    }

    /// The value of a property; the last one if it is set twice, as Godot
    /// keeps it.
    pub fn property(&self, key: &str) -> Option<Value> {
        self.properties()
            .filter(|property| property.key() == key)
            .last()?
            .value()
    }
}

impl Header {
    /// The tag's name, as Godot reads it: `node`, or `someprop.Android`; in
    /// a config file, the text between the brackets, trimmed.
    pub fn name(&self) -> Option<String> {
        let mut name = String::new();
        for token in tokens(&self.0) {
            match token.kind() {
                K::IDENTIFIER | K::PERIOD | K::COLON => name.push_str(token.text()),
                K::SECTION_NAME => return Some(token.text().trim().replace("\\]", "]")),
                _ => {}
            }
        }
        (!name.is_empty()).then_some(name)
    }

    pub fn fields(&self) -> impl Iterator<Item = Field> + use<> {
        children(&self.0)
    }

    /// A field; the last one if it is written twice.
    pub fn field(&self, name: &str) -> Option<Value> {
        self.fields()
            .filter(|field| field.name().as_deref() == Some(name))
            .last()?
            .value()
    }
}

impl Field {
    pub fn name(&self) -> Option<String> {
        tokens(&self.0)
            .find(|token| token.kind() == K::IDENTIFIER)
            .map(|token| token.text().to_string())
    }

    pub fn value(&self) -> Option<Value> {
        children(&self.0).next()
    }
}

impl Property {
    /// The key, as Godot reads it: whitespace and comments inside it are
    /// dropped, and a quoted part replaces what came before it.
    pub fn key(&self) -> String {
        let mut key = String::new();
        for token in tokens(&self.0) {
            match token.kind() {
                K::KEY => key.push_str(token.text()),
                K::STRING => key = decode(&token),
                K::EQUAL => break,
                _ => {}
            }
        }
        key
    }

    pub fn value(&self) -> Option<Value> {
        children(&self.0).next()
    }
}

/// The text of a string or StringName token, decoded.
fn decode(token: &SyntaxToken) -> String {
    let text = token.text();
    let quote = text.find('"').unwrap_or(0);
    scan_string(text, quote).value.unwrap_or_default()
}

impl Value {
    fn token(&self) -> Option<SyntaxToken> {
        tokens(&self.0).find(|token| !token.kind().is_trivia())
    }

    fn literal(&self) -> Option<SyntaxToken> {
        if self.0.kind() == K::LITERAL {
            self.token()
        } else {
            None
        }
    }

    /// A string or a StringName, decoded.
    pub fn as_str(&self) -> Option<String> {
        let token = self.literal()?;
        matches!(token.kind(), K::STRING | K::STRING_NAME).then(|| decode(&token))
    }

    pub fn as_int(&self) -> Option<i64> {
        let token = self.literal()?;
        if token.kind() == K::INT {
            token.text().parse().ok()
        } else {
            None
        }
    }

    /// A number: an integer, a float, `inf`, `-inf` or `nan`.
    pub fn as_float(&self) -> Option<f64> {
        let token = self.literal()?;
        match (token.kind(), token.text()) {
            (K::INT | K::FLOAT, text) => text.parse().ok(),
            (K::IDENTIFIER, "inf") => Some(f64::INFINITY),
            (K::IDENTIFIER, "-inf" | "inf_neg") => Some(f64::NEG_INFINITY),
            (K::IDENTIFIER, "nan") => Some(f64::NAN),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self.literal()?.text() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }

    pub fn is_null(&self) -> bool {
        self.literal()
            .is_some_and(|token| matches!(token.text(), "null" | "nil"))
    }

    /// The name of a constructor: `Vector2`, `ExtResource`, `Array`...
    pub fn constructor(&self) -> Option<String> {
        if self.0.kind() != K::CONSTRUCTOR {
            return None;
        }
        Some(self.token()?.text().to_string())
    }

    /// A constructor's arguments, or an array's items, or the items of a
    /// typed array: `Array[int]([1, 2])` gives `1` and `2`.
    pub fn items(&self) -> Vec<Value> {
        match self.0.kind() {
            K::ARRAY => children(&self.0).collect(),
            K::CONSTRUCTOR => {
                let values: Vec<Value> = children(&self.0).collect();
                match values.as_slice() {
                    [only] if only.0.kind() == K::ARRAY => only.items(),
                    _ => values,
                }
            }
            _ => Vec::new(),
        }
    }

    /// A dictionary's entries, or those of a typed dictionary or an
    /// `Object(...)`.
    pub fn entries(&self) -> Vec<Entry> {
        match self.0.kind() {
            K::DICTIONARY => children(&self.0).collect(),
            K::CONSTRUCTOR => {
                let entries: Vec<Entry> = children(&self.0).collect();
                if !entries.is_empty() {
                    return entries;
                }
                children::<Value>(&self.0)
                    .find(|value| value.0.kind() == K::DICTIONARY)
                    .map(|value| value.entries())
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        }
    }

    /// The types of a typed `Array` or `Dictionary`, or the class of an
    /// `Object(...)`, as written: `int`, `Node`, `ExtResource("2")`.
    pub fn type_arguments(&self) -> Vec<String> {
        self.0
            .children()
            .filter(|node| node.kind() == K::TYPE)
            .map(|node| node.text().to_string().trim().to_string())
            .collect()
    }

    fn reference(&self, constructor: &str) -> Option<String> {
        if self.constructor()? != constructor {
            return None;
        }
        let argument = self.items().into_iter().next()?;
        argument
            .as_str()
            .or_else(|| argument.as_int().map(|id| id.to_string()))
    }

    /// The id in `ExtResource("1_abc")`.
    pub fn ext_resource_id(&self) -> Option<String> {
        self.reference("ExtResource")
    }

    /// The id in `SubResource("RectangleShape2D_x")`.
    pub fn sub_resource_id(&self) -> Option<String> {
        self.reference("SubResource")
    }

    /// The path in `NodePath("../Player")`.
    pub fn node_path(&self) -> Option<String> {
        if self.constructor()? != "NodePath" {
            return None;
        }
        self.items().into_iter().next()?.as_str()
    }
}

impl Entry {
    pub fn key(&self) -> Option<Value> {
        children(&self.0).next()
    }

    pub fn value(&self) -> Option<Value> {
        children(&self.0).nth(1)
    }
}
