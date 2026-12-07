//! Typed access to a shader tree. Every accessor returns an `Option` or an
//! empty list when the tree has errors where it looks.

use super::{ShaderKind as K, SyntaxNode, SyntaxToken};

/// A typed view of a node of a shader tree.
pub trait AstNode: Sized {
    fn can_cast(kind: K) -> bool;
    fn cast(node: SyntaxNode) -> Option<Self>;
    fn syntax(&self) -> &SyntaxNode;
}

macro_rules! ast_node {
    ($(#[$doc:meta])* $name:ident, $kind:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash)]
        pub struct $name(SyntaxNode);

        impl AstNode for $name {
            fn can_cast(kind: K) -> bool {
                kind == K::$kind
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
    /// The whole shader.
    ShaderFile,
    SHADER
);
ast_node!(
    /// `uniform float speed : hint_range(0, 10) = 1.0;`
    Uniform,
    UNIFORM_DECL
);
ast_node!(
    /// `hint_range(0, 10)`, `source_color`, `filter_linear`.
    Hint,
    HINT
);
ast_node!(
    /// `varying vec3 world_position;`
    Varying,
    VARYING_DECL
);
ast_node!(
    /// `const float SPEED = 2.0, SLOW = 0.5;`
    Constant,
    CONST_DECL
);
ast_node!(
    /// A name of a declaration, with its value: `SPEED = 2.0`.
    Declarator,
    DECLARATOR
);
ast_node!(
    /// `struct Light { vec3 color; float energy; };`
    Struct,
    STRUCT_DECL
);
ast_node!(
    /// `vec3 color;` in a struct.
    Member,
    MEMBER_DECL
);
ast_node!(
    /// `void fragment() { ... }`
    Function,
    FUNCTION_DECL
);
ast_node!(
    /// `inout vec3 color`
    Param,
    PARAM
);

fn children<N: AstNode>(node: &SyntaxNode) -> impl Iterator<Item = N> + use<N> {
    node.children().filter_map(N::cast)
}

fn tokens(node: &SyntaxNode) -> impl Iterator<Item = SyntaxToken> + use<> {
    node.children_with_tokens()
        .filter_map(|element| element.into_token())
}

fn text_of(node: &SyntaxNode, kind: K) -> Option<String> {
    tokens(node)
        .find(|token| token.kind() == kind)
        .map(|token| token.text().to_string())
}

/// The type of a declaration: a type keyword, or the name of a struct (the
/// identifier before the declared name).
fn type_name(node: &SyntaxNode) -> Option<String> {
    let mut identifiers = 0;
    for token in tokens(node) {
        match token.kind() {
            K::TYPE_KW => return Some(token.text().to_string()),
            K::IDENTIFIER => {
                identifiers += 1;
                if identifiers == 1 {
                    // A struct type, when a name follows.
                    let name_follows = token
                        .siblings_with_tokens(rowan::Direction::Next)
                        .skip(1)
                        .any(|element| matches!(element.kind(), K::IDENTIFIER | K::DECLARATOR));
                    if name_follows {
                        return Some(token.text().to_string());
                    }
                }
            }
            _ => {}
        }
    }
    None
}

/// The last identifier among the node's own tokens: the declared name.
fn last_identifier(node: &SyntaxNode) -> Option<String> {
    tokens(node)
        .filter(|token| token.kind() == K::IDENTIFIER)
        .last()
        .map(|token| token.text().to_string())
}

fn has_array_size(node: &SyntaxNode) -> bool {
    node.children().any(|child| child.kind() == K::ARRAY_SIZE)
}

/// The expression after `=` among the node's children.
fn value_after_assign(node: &SyntaxNode) -> Option<SyntaxNode> {
    let mut after = false;
    for element in node.children_with_tokens() {
        match element {
            rowan::NodeOrToken::Token(token) => {
                if token.kind() == K::OPERATOR && token.text() == "=" {
                    after = true;
                }
            }
            rowan::NodeOrToken::Node(child) => {
                if after {
                    return Some(child);
                }
            }
        }
    }
    None
}

impl ShaderFile {
    /// The name after `shader_type`.
    pub fn shader_type(&self) -> Option<String> {
        let declaration = self
            .0
            .children()
            .find(|node| node.kind() == K::SHADER_TYPE_DECL)?;
        text_of(&declaration, K::IDENTIFIER)
    }

    /// The modes of every `render_mode`, in order.
    pub fn render_modes(&self) -> Vec<String> {
        self.modes(K::RENDER_MODE_DECL)
    }

    /// The modes of every `stencil_mode`, in order; the reference value is
    /// not among them.
    pub fn stencil_modes(&self) -> Vec<String> {
        self.modes(K::STENCIL_MODE_DECL)
    }

    fn modes(&self, kind: K) -> Vec<String> {
        self.0
            .children()
            .filter(|node| node.kind() == kind)
            .flat_map(|node| {
                tokens(&node)
                    .filter(|token| token.kind() == K::IDENTIFIER)
                    .map(|token| token.text().to_string())
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    pub fn uniforms(&self) -> impl Iterator<Item = Uniform> + use<> {
        children(&self.0)
    }

    pub fn varyings(&self) -> impl Iterator<Item = Varying> + use<> {
        children(&self.0)
    }

    pub fn constants(&self) -> impl Iterator<Item = Constant> + use<> {
        children(&self.0)
    }

    pub fn structs(&self) -> impl Iterator<Item = Struct> + use<> {
        children(&self.0)
    }

    pub fn functions(&self) -> impl Iterator<Item = Function> + use<> {
        children(&self.0)
    }

    pub fn function(&self, name: &str) -> Option<Function> {
        self.functions()
            .find(|function| function.name().as_deref() == Some(name))
    }
}

impl Uniform {
    pub fn name(&self) -> Option<String> {
        last_identifier(&self.0)
    }

    /// `float`, `sampler2D`...
    pub fn type_name(&self) -> Option<String> {
        text_of(&self.0, K::TYPE_KW)
    }

    pub fn is_array(&self) -> bool {
        has_array_size(&self.0)
    }

    /// `global` or `instance`, for `global uniform` and `instance uniform`.
    pub fn scope(&self) -> Option<String> {
        tokens(&self.0)
            .find(|token| {
                token.kind() == K::KEYWORD && matches!(token.text(), "global" | "instance")
            })
            .map(|token| token.text().to_string())
    }

    pub fn hints(&self) -> impl Iterator<Item = Hint> + use<> {
        children(&self.0)
    }

    /// The default value, after `=`.
    pub fn default_value(&self) -> Option<SyntaxNode> {
        value_after_assign(&self.0)
    }
}

impl Hint {
    /// `hint_range`, `source_color`...
    pub fn name(&self) -> Option<String> {
        text_of(&self.0, K::HINT_KW)
    }

    /// The expressions between the parentheses (the strings of
    /// `hint_enum` are tokens, not among them).
    pub fn arguments(&self) -> impl Iterator<Item = SyntaxNode> + use<> {
        self.0.children()
    }
}

impl Varying {
    pub fn name(&self) -> Option<String> {
        last_identifier(&self.0)
    }

    pub fn type_name(&self) -> Option<String> {
        text_of(&self.0, K::TYPE_KW)
    }

    /// `flat` or `smooth`.
    pub fn interpolation(&self) -> Option<String> {
        text_of(&self.0, K::INTERPOLATION_KW)
    }
}

impl Constant {
    pub fn type_name(&self) -> Option<String> {
        type_name(&self.0)
    }

    pub fn declarators(&self) -> impl Iterator<Item = Declarator> + use<> {
        children(&self.0)
    }
}

impl Declarator {
    pub fn name(&self) -> Option<String> {
        text_of(&self.0, K::IDENTIFIER)
    }

    pub fn is_array(&self) -> bool {
        has_array_size(&self.0)
    }

    /// The value after `=`.
    pub fn value(&self) -> Option<SyntaxNode> {
        value_after_assign(&self.0)
    }
}

impl Struct {
    pub fn name(&self) -> Option<String> {
        text_of(&self.0, K::IDENTIFIER)
    }

    pub fn members(&self) -> impl Iterator<Item = Member> + use<> {
        children(&self.0)
    }
}

impl Member {
    pub fn type_name(&self) -> Option<String> {
        type_name(&self.0)
    }

    /// The names it declares: `float a, b;` has two.
    pub fn names(&self) -> Vec<String> {
        let struct_type = !tokens(&self.0).any(|token| token.kind() == K::TYPE_KW);
        tokens(&self.0)
            .filter(|token| token.kind() == K::IDENTIFIER)
            .skip(usize::from(struct_type))
            .map(|token| token.text().to_string())
            .collect()
    }
}

impl Function {
    pub fn name(&self) -> Option<String> {
        last_identifier(&self.0)
    }

    /// `void`, `vec3`, or a struct's name.
    pub fn return_type(&self) -> Option<String> {
        type_name(&self.0)
    }

    pub fn params(&self) -> impl Iterator<Item = Param> + use<> {
        self.0
            .children()
            .find(|node| node.kind() == K::PARAM_LIST)
            .into_iter()
            .flat_map(|list| children::<Param>(&list))
    }

    /// The `BLOCK` of its body.
    pub fn body(&self) -> Option<SyntaxNode> {
        self.0.children().find(|node| node.kind() == K::BLOCK)
    }
}

impl Param {
    pub fn name(&self) -> Option<String> {
        last_identifier(&self.0)
    }

    pub fn type_name(&self) -> Option<String> {
        type_name(&self.0)
    }

    /// `in`, `out` or `inout`, when written.
    pub fn qualifier(&self) -> Option<String> {
        tokens(&self.0)
            .find(|token| {
                token.kind() == K::KEYWORD && matches!(token.text(), "in" | "out" | "inout")
            })
            .map(|token| token.text().to_string())
    }

    pub fn is_const(&self) -> bool {
        tokens(&self.0).any(|token| token.kind() == K::KEYWORD && token.text() == "const")
    }
}
