//! Tests checked against Godot 4.7: every expected error is the one Godot
//! prints when it compiles the shader.

use super::*;

/// A shader and Godot's error: (line, message).
const CASES: &[(&str, Option<(usize, &str)>)] = &[
    (
        "shader_type spatial;\nconst float C[2] = { 1.0, 2.0 };\nvoid fragment() {\n\tfloat a[3] = float[3](1.0, 2.0, 3.0);\n\tfloat b[] = { 1.0 };\n\tALBEDO = vec3(a[0] + b[0] + float(a.length()) + C[1]);\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a[0];\n}\n",
        Some((3, "Expected a positive integer constant.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tbreak;\n}\n",
        Some((
            3,
            "'break' is not allowed outside of a loop or 'switch' statement.",
        )),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0 $ 2.0;\n}\n",
        Some((3, "Tokenizer: Unknown character #36: '$'")),
    ),
    (
        "shader_type spatial; // c\n/* block\n comment */ void /**/ fragment() {\n\t// a\n\tALBEDO = vec3(1.0); /* b */\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfor (int i = 0; i < 2; i++) {\n\t\tswitch (i) {\n\t\t\tcase 0:\n\t\t\t\tcontinue;\n\t\t}\n\t}\n}\n",
        Some((6, "'continue' is not allowed outside of a loop.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tint i = 0;\n\tswitch (i) {\n\t\tdefault:\n\t\t\tbreak;\n\t\tcase 0:\n\t\t\tbreak;\n\t}\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nvoid vertex() {\n\tdiscard;\n}\n",
        Some((
            3,
            "'discard' cannot be used within the 'vertex' processor function.",
        )),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0 +\n",
        Some((4, "Expected expression, found: ''.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0;\n",
        Some((4, "Expected expression, found: ''.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tint i;\n\tfor (i = 0; i < 2; i++) {}\n}\n",
        Some((
            4,
            "The left expression is expected to be a variable declaration.",
        )),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfor (;;) {\n\t\tbreak;\n\t}\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nfloat f() {\n\tfloat a = 1.0;\n}\n",
        Some((
            4,
            "Expected at least one 'return' statement in a non-void function.",
        )),
    ),
    (
        "shader_type spatial;\nconst float x;\n",
        Some((2, "Expected initialization of constant.")),
    ),
    (
        "shader_type spatial;\nfloat x = 1.0;\n",
        Some((
            2,
            "Global non-constant variables are not supported. Expected 'const' keyword before constant definition.",
        )),
    ),
    (
        "shader_type spatial;\ngroup_uniforms;\n",
        Some((2, "Group needs to be opened before.")),
    ),
    (
        "shader_type spatial\nvoid fragment() {}\n",
        Some((1, "Expected a ';' after 'shader_type spatial'.")),
    ),
    (
        "shader_type spatial;\nuniform float f : hint_rnge(0.0, 1.0);\n",
        Some((2, "Expected valid type hint after ':'.")),
    ),
    (
        "shader_type spatial;\nuniform float f : hint_range(0.0 1.0);\n",
        Some((2, "Expected a ','.")),
    ),
    (
        "shader_type spatial;\nuniform sa\"mpler2D tex;\n",
        Some((2, "Unexpected end of string.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tALBEDO = vec3(1.0).;\n}\n",
        Some((3, "Expected an identifier as a member.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tALBEDO = vec3(1.0)\n}\n",
        Some((4, "Expected a ';'.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0e;\n}\n",
        Some((3, "Invalid (float) numeric constant")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 2f;\n}\n",
        Some((3, "Invalid (float) numeric constant")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0 ! 2.0;\n}\n",
        Some((3, "Invalid token for the operator: 'OP_NOT'.")),
    ),
    (
        "shader_type spatial;\nrender_mode unshaded, blend_mixx;\n",
        Some((2, "Invalid render mode: 'blend_mixx'.")),
    ),
    (
        "shader_type spatial;\nrender_mode unshaded, unshaded;\n",
        Some((2, "Duplicated render mode: 'unshaded'.")),
    ),
    (
        "shader_type spatial;\nrender_mode blend_mix, blend_add;\n",
        Some((
            2,
            "Redefinition of render mode: 'blend_add'. The 'blend' mode has already been set to 'blend_mix'.",
        )),
    ),
    (
        "shader_type spatial;\nrender_mode unshaded hint_range;\n",
        Some((2, "Unexpected token: 'HINT_ENUM'.")),
    ),
    (
        "shader_type spatial;\nfloat f() {\n\treturn;\n}\n",
        Some((3, "Expected 'return' with an expression of type 'float'.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\treturn;\n}\n",
        Some((
            3,
            "Using 'return' in the 'fragment' processor function is incorrect.",
        )),
    ),
    (
        "shader_type spatial;\nvoid f() {\n\treturn 1.0;\n}\n",
        Some((3, "'void' function cannot return a value.")),
    ),
    (
        "shader_type spatial;\nshader_type spatial;\n",
        Some((2, "Shader type is already defined.")),
    ),
    (
        "shader_type spatial;\nuniform int mode : hint_enum(\"A, \"B\");\n",
        Some((2, "Expected ',' or ')' after string constant.")),
    ),
    (
        "shader_type spatial;\nstruct Light {\n\tvec3 color;\n\tfloat energy;\n};\nvoid fragment() {\n\tLight l = Light(vec3(1.0));\n}\n",
        Some((7, "Expected a ','.")),
    ),
    (
        "shader_type spatial;\nstruct S {\n};\n",
        Some((3, "Empty structs are not allowed.")),
    ),
    (
        "shader_type spatial;\nstruct S {\n\tstruct T\n};\n",
        Some((3, "Nested structs are not allowed.")),
    ),
    (
        "shader_type spatial;\nstruct Light {\n\tvec3 color;\n\tfloat energy, range;\n};\nLight make(vec3 c) {\n\treturn Light(c, 1.0, 2.0);\n}\nvoid fragment() {\n\tLight l = make(vec3(1.0));\n\tALBEDO = l.color;\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tint i = 0;\n\tswitch (i) {\n\t\tcase 0:\n\t\t\ti = 1;\n\t\t\tbreak;\n\t\tdefault:\n\t\t\tbreak;\n\t}\n\ti = 2;\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tint i = 0;\n\tswitch (i) {\n\t\tcase 0:\n\t\t\ti = 1;\n\t}\n\ti = 2;\n}\n",
        Some((8, "Expected expression, found: 'OP_ASSIGN'.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = 1.0 : 2.0;\n}\n",
        Some((3, "Missing matching ':' for select operator.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = true ? 1.0 : false ? 2.0 : 3.0;\n}\n",
        None,
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tALBEDO = vec3((1.0);\n}\n",
        Some((3, "Expected ',' or ')' after argument.")),
    ),
    (
        "shader_type spatial;\nvarying float v 2;\n",
        Some((2, "Expected a ';' or '['.")),
    ),
    (
        "shader_type spatial;\nvoid fragment() {\n\tfloat a = void;\n}\n",
        Some((3, "Void value not allowed in expression.")),
    ),
];

#[test]
fn errors_are_godots() {
    for (source, expected) in CASES {
        let tree = parse(*source);
        let found = tree
            .errors()
            .first()
            .map(|error| (error.start.line, error.message.clone()));
        let expected = expected.map(|(line, message)| (line, message.to_string()));
        assert_eq!(found, expected, "{source}");
        assert_eq!(tree.root().to_string(), *source);
    }
}

const SHADER: &str = "\u{feff}shader_type canvas_item;
render_mode blend_add, unshaded;

// Colors.
group_uniforms colors;
uniform vec4 tint : source_color = vec4(1.0);
global uniform float strength;
uniform sampler2D noise : filter_linear, repeat_enable;
uniform int mode : hint_enum(\"A\", \"B\") = 0;
uniform float seed : no_storage, no_editor;
group_uniforms;

varying flat int index;
const float SPEED = 2.0, SLOW = SPEED / 4.0;

struct Wave {
\tfloat height;
\tvec2 direction, origin;
};

/* Moves along a wave. */
vec2 offset(Wave wave, inout float t, const in float scale) {
\tt += SPEED;
\treturn wave.direction * sin(t) * scale;
}

void fragment() {
\tWave w = Wave(1.0, vec2(1.0, 0.0), vec2(0.0));
\tfloat t = TIME;
\tfor (int i = 0; i < 3; i++) {
\t\tif (i == 1) continue; else t *= 0.5;
\t}
\tCOLOR = tint * texture(noise, UV + offset(w, t, 1.0)).r > 0.5 ? vec4(1.0) : vec4(0.0);
}
";

#[test]
fn typed_layer() {
    let tree = parse(SHADER);
    assert!(tree.errors().is_empty(), "{:?}", tree.errors());
    assert_eq!(tree.root().to_string(), SHADER);
    let file = tree.file();
    assert_eq!(file.shader_type().as_deref(), Some("canvas_item"));
    assert_eq!(file.render_modes(), ["blend_add", "unshaded"]);

    let uniforms: Vec<_> = file.uniforms().collect();
    let names: Vec<_> = uniforms.iter().filter_map(|u| u.name()).collect();
    assert_eq!(names, ["tint", "strength", "noise", "mode", "seed"]);
    assert_eq!(uniforms[0].type_name().as_deref(), Some("vec4"));
    let hints: Vec<_> = uniforms[2].hints().filter_map(|h| h.name()).collect();
    assert_eq!(hints, ["filter_linear", "repeat_enable"]);
    let hints: Vec<_> = uniforms[4].hints().filter_map(|h| h.name()).collect();
    assert_eq!(hints, ["no_storage", "no_editor"]);
    assert_eq!(
        uniforms[0].default_value().unwrap().to_string(),
        "vec4(1.0)"
    );
    assert_eq!(uniforms[1].scope().as_deref(), Some("global"));
    assert_eq!(uniforms[0].scope(), None);

    let varying = file.varyings().next().unwrap();
    assert_eq!(varying.name().as_deref(), Some("index"));
    assert_eq!(varying.interpolation().as_deref(), Some("flat"));

    let constant = file.constants().next().unwrap();
    assert_eq!(constant.type_name().as_deref(), Some("float"));
    let declarators: Vec<_> = constant
        .declarators()
        .map(|d| (d.name().unwrap(), d.value().unwrap().to_string()))
        .collect();
    assert_eq!(
        declarators,
        [
            ("SPEED".to_string(), "2.0".to_string()),
            ("SLOW".to_string(), "SPEED / 4.0".to_string())
        ]
    );

    let wave = file.structs().next().unwrap();
    assert_eq!(wave.name().as_deref(), Some("Wave"));
    let members: Vec<_> = wave.members().flat_map(|m| m.names()).collect();
    assert_eq!(members, ["height", "direction", "origin"]);

    let offset = file.function("offset").unwrap();
    assert_eq!(offset.return_type().as_deref(), Some("vec2"));
    let params: Vec<_> = offset
        .params()
        .map(|p| {
            (
                p.name().unwrap(),
                p.type_name().unwrap(),
                p.qualifier(),
                p.is_const(),
            )
        })
        .collect();
    assert_eq!(
        params,
        [
            ("wave".to_string(), "Wave".to_string(), None, false),
            (
                "t".to_string(),
                "float".to_string(),
                Some("inout".to_string()),
                false
            ),
            (
                "scale".to_string(),
                "float".to_string(),
                Some("in".to_string()),
                true
            ),
        ]
    );
    assert!(offset.body().is_some());
    assert_eq!(file.functions().count(), 2);
}

#[test]
fn expressions_follow_godots_priorities() {
    let tree = parse(
        "shader_type spatial;\nvoid fragment() {\n\tALBEDO.r = 1.0 + 2.0 * -3.0 < 4.0 || false ? 1.0 : 0.0;\n}\n",
    );
    assert!(tree.errors().is_empty());
    let statement = tree
        .root()
        .descendants()
        .find(|node| node.kind() == ShaderKind::EXPR_STMT)
        .unwrap();
    let assignment = statement.first_child().unwrap();
    assert_eq!(assignment.kind(), ShaderKind::BINARY_EXPR);
    let value = assignment.children().nth(1).unwrap();
    assert_eq!(value.kind(), ShaderKind::TERNARY_EXPR);
    let condition = value.first_child().unwrap();
    assert_eq!(condition.to_string(), "1.0 + 2.0 * -3.0 < 4.0 || false");
    assert_eq!(condition.kind(), ShaderKind::BINARY_EXPR);
    let comparison = condition.first_child().unwrap();
    assert_eq!(comparison.to_string(), "1.0 + 2.0 * -3.0 < 4.0");
}

#[test]
fn includes_have_no_shader_type() {
    let tree = parse_include("float half_of(float x) {\n\treturn x / 2.0;\n}\n");
    assert!(tree.errors().is_empty());
    assert_eq!(tree.shader_type(), None);
    assert_eq!(
        tree.file().function("half_of").unwrap().name().as_deref(),
        Some("half_of")
    );
    // In a shader, the same code lacks its `shader_type`.
    assert!(parse("float half_of(float x) {\n\treturn x / 2.0;\n}\n").has_errors());
}

#[test]
fn directives_turn_errors_off() {
    let source = "shader_type spatial;\n#define AMOUNT 2.0 \\\n\t* 1.0\n#include \"res://common.gdshaderinc\"\nvoid fragment() {\n#ifdef AMOUNT\n\tALBEDO = vec3(AMOUNT);\n#endif\n}\n";
    let tree = parse(source);
    assert!(tree.errors().is_empty());
    assert_eq!(tree.root().to_string(), source);
    let directives: Vec<_> = tree
        .root()
        .descendants_with_tokens()
        .filter(|element| element.kind() == ShaderKind::DIRECTIVE)
        .map(|element| element.to_string())
        .collect();
    assert_eq!(
        directives,
        [
            "#define AMOUNT 2.0 \\\n\t* 1.0",
            "#include \"res://common.gdshaderinc\"",
            "#ifdef AMOUNT",
            "#endif"
        ]
    );
    // The code around them is parsed.
    assert!(tree.file().function("fragment").is_some());
}

#[test]
fn block_comment_mismatch() {
    // Godot's preprocessor reports it (the editor shows it); a running game
    // compiles the code as it is.
    let tree = parse("shader_type spatial;\n\n/* open\nvoid fragment() {}\n");
    let error = &tree.errors()[0];
    assert_eq!(
        (error.start.line, error.message.as_str()),
        (3, "Block comment mismatch")
    );
}

#[test]
fn recovery_keeps_the_rest() {
    let source = "shader_type spatial;\nuniform float a = ;\nvoid vertex() {\n\tVERTEX.y += 1.0;\n}\nvoid fragment() {\n\tALBEDO = vec3(1.0);\n}\n";
    let tree = parse(source);
    assert_eq!(tree.errors().len(), 1);
    assert_eq!(tree.errors()[0].start.line, 2);
    assert_eq!(tree.root().to_string(), source);
    assert!(tree.file().function("vertex").is_some());
    assert!(tree.file().function("fragment").is_some());
    let errors = tree
        .root()
        .descendants()
        .filter(|node| node.kind() == ShaderKind::ERROR)
        .count();
    assert_eq!(errors, 1);
}

#[test]
fn comment_between_characters_joins_them() {
    // Godot removes comments before tokenizing: `float/**/x` is `floatx`.
    let tree = parse("shader_type spatial;\nfloat/**/x;\n");
    let error = &tree.errors()[0];
    assert_eq!(
        error.message,
        "Expected constant, function, uniform or varying."
    );
    assert_eq!(error.start.line, 2);
}
