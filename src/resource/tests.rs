//! The errors below were all checked against Godot 4.7.2, loading each file
//! with `ResourceLoader.load` (or `ConfigFile.load`). The message Godot
//! prints is in a comment where it differs.

use super::*;

/// The first error: its line and message. Every tree must give back its
/// source.
fn error(source: &str) -> Option<(usize, String)> {
    first(parse(source), source)
}

fn config_error(source: &str) -> Option<(usize, String)> {
    first(parse_config(source), source)
}

fn first(tree: ResourceTree, source: &str) -> Option<(usize, String)> {
    assert_eq!(tree.root().to_string(), source, "the tree is lossless");
    let errors = tree.errors();
    assert!(errors.len() <= 1, "Godot stops at its first error");
    errors
        .first()
        .map(|error| (error.start.line, error.message.clone()))
}

fn err(line: usize, message: &str) -> Option<(usize, String)> {
    Some((line, message.to_string()))
}

const SCENE: &str = r#"[gd_scene load_steps=3 format=3 uid="uid://b1"]

[ext_resource type="Script" uid="uid://c2" path="res://player.gd" id="1_abc"]
[ext_resource type="Texture2D" path="res://icon.svg" id="2"]

[sub_resource type="RectangleShape2D" id="RectangleShape2D_x"]
size = Vector2(32, 64.5)

[node name="Player" type="CharacterBody2D" groups=["players", &"actors"]]
script = ExtResource("1_abc")
metadata/_edit_group_ = true
theme_override_colors/font_color = Color(1, 0.5, 0, 1)

; A comment.
[node name="Shape" type="CollisionShape2D" parent="."]
shape = SubResource("RectangleShape2D_x")
transform = Transform2D(1, 0, 0, 1, -inf, nan)
"data" = {
"list": Array[int]([1, 2, 3]),
&"name": PackedStringArray("a", "b",),
"node": NodePath("../Player"),
"typed": Dictionary[String, ExtResource("1_abc")]({}),
"object": Object(Node, "name": "x"),
"bytes": PackedByteArray("AAEC"),
"color": #ff8800
}

[node name="Sprite" parent="." instance=ExtResource("2")]

[connection signal="ready" from="." to="Shape" method="_on_ready" flags=3]

[editable path="Sprite"]
"#;

#[test]
fn a_scene_parses_without_errors() {
    assert_eq!(error(SCENE), None);
}

#[test]
fn the_typed_tree_reads_sections_fields_and_properties() {
    let tree = parse(SCENE);
    let file = tree.file();
    let header = file.header().unwrap();
    assert_eq!(header.name().as_deref(), Some("gd_scene"));
    assert_eq!(header.field("format").unwrap().as_int(), Some(3));

    let names: Vec<String> = file.sections().filter_map(|s| s.name()).collect();
    assert_eq!(
        names,
        [
            "gd_scene",
            "ext_resource",
            "ext_resource",
            "sub_resource",
            "node",
            "node",
            "node",
            "connection",
            "editable"
        ]
    );

    let script = file.section("ext_resource").unwrap();
    assert_eq!(script.field_str("path").as_deref(), Some("res://player.gd"));
    assert_eq!(script.field_str("id").as_deref(), Some("1_abc"));

    let player = file.section("node").unwrap();
    assert_eq!(player.field_str("name").as_deref(), Some("Player"));
    let groups: Vec<String> = player
        .field("groups")
        .unwrap()
        .items()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert_eq!(groups, ["players", "actors"]);
    let keys: Vec<String> = player.properties().map(|p| p.key()).collect();
    assert_eq!(
        keys,
        [
            "script",
            "metadata/_edit_group_",
            "theme_override_colors/font_color"
        ]
    );
    let script = player.property("script").unwrap();
    assert_eq!(script.ext_resource_id().as_deref(), Some("1_abc"));
    assert_eq!(
        player.property("metadata/_edit_group_").unwrap().as_bool(),
        Some(true)
    );
    let color = player.property("theme_override_colors/font_color").unwrap();
    assert_eq!(color.constructor().as_deref(), Some("Color"));
    let channels: Vec<f64> = color.items().iter().filter_map(Value::as_float).collect();
    assert_eq!(channels, [1.0, 0.5, 0.0, 1.0]);

    let shape = file
        .sections()
        .find(|s| s.field_str("name").as_deref() == Some("Shape"))
        .unwrap();
    assert_eq!(
        shape
            .property("shape")
            .unwrap()
            .sub_resource_id()
            .as_deref(),
        Some("RectangleShape2D_x")
    );
    let data = shape.property("data").unwrap();
    let entries = data.entries();
    let key = |i: usize| entries[i].key().unwrap().as_str().unwrap();
    assert_eq!(key(0), "list");
    let list = entries[0].value().unwrap();
    assert_eq!(list.type_arguments(), ["int"]);
    let numbers: Vec<i64> = list.items().iter().filter_map(Value::as_int).collect();
    assert_eq!(numbers, [1, 2, 3]);
    assert_eq!(key(1), "name");
    assert_eq!(
        entries[2].value().unwrap().node_path().as_deref(),
        Some("../Player")
    );
    assert_eq!(
        entries[3].value().unwrap().type_arguments(),
        ["String", "ExtResource(\"1_abc\")"]
    );
    let object = entries[4].value().unwrap();
    assert_eq!(object.type_arguments(), ["Node"]);
    assert_eq!(
        object.entries()[0].value().unwrap().as_str().as_deref(),
        Some("x")
    );
}

#[test]
fn a_property_key_is_read_as_godot_reads_it() {
    let source =
        "[gd_resource type=\"Resource\" format=3]\n[resource]\nsome key = 1\n\"quoted key\" = 2\n";
    let tree = parse(source);
    let resource = tree.file().section("resource").unwrap();
    let keys: Vec<String> = resource.properties().map(|p| p.key()).collect();
    // Godot drops whitespace inside a key.
    assert_eq!(keys, ["somekey", "quoted key"]);
}

#[test]
fn config_files_have_raw_section_names() {
    let source = "; Engine configuration file.\nconfig_version=5\n\n[application]\n\nconfig/name=\"Game\"\nrun/main_scene=\"uid://x\"\n\n[a b\\]c]\nkey=PackedStringArray(\"4.7\")\n";
    assert_eq!(config_error(source), None);
    let tree = parse_config(source);
    let file = tree.file();
    let version: Vec<String> = file.properties().map(|p| p.key()).collect();
    assert_eq!(version, ["config_version"]);
    let application = file.section("application").unwrap();
    assert_eq!(
        application
            .property("config/name")
            .unwrap()
            .as_str()
            .as_deref(),
        Some("Game")
    );
    assert!(file.section("a b]c").is_some());
}

#[test]
fn errors_of_the_first_tag() {
    // Godot prints "Parse Error: ." for an empty file.
    assert_eq!(error(""), err(1, "Unexpected end of file"));
    assert_eq!(error("hello\n"), err(1, "Expected '['"));
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=5]\n[resource]\n"),
        err(1, "Saved with newer format version")
    );
    assert_eq!(
        error("[gd_resource format=3]\n[resource]\n"),
        err(1, "Missing 'type' field in 'gd_resource' tag")
    );
    assert_eq!(
        error("[gd_sprite format=3]\n[resource]\n"),
        err(1, "Unrecognized file type 'gd_sprite'")
    );
    assert_eq!(
        error("[gd_scene format=3"),
        err(1, "Unexpected EOF while parsing tag 'gd_scene'")
    );
}

#[test]
fn any_error_in_the_second_tag_is_an_unexpected_end_of_file() {
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=3]\n"),
        err(2, "Unexpected end of file")
    );
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=3]\n[resource stuff]\n"),
        err(2, "Unexpected end of file")
    );
}

#[test]
fn errors_of_the_loader() {
    assert_eq!(
        error("[gd_scene format=3]\n\n[ext_resource type=\"Script\" id=\"1\"]\n"),
        err(3, "Missing 'path' in external resource tag")
    );
    // Godot prints "Parse Error: ." for the end of the file here.
    assert_eq!(
        error(
            "[gd_resource type=\"Resource\" format=3]\n\n[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\n"
        ),
        err(4, "Unexpected end of file")
    );
    assert_eq!(
        error(
            "[gd_resource type=\"Resource\" format=3]\n\n[sub_resource type=\"Resource\" id=\"1\"]\nx = 1\n"
        ),
        err(5, "Unexpected end of file")
    );
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=3]\n[foo]\n"),
        err(2, "Unknown tag 'foo' in file")
    );
    assert_eq!(
        error(
            "[gd_resource type=\"Resource\" format=3]\n[ext_resource type=\"Script\" path=\"res://a.gd\" id=\"1\"]\nx = 1\n"
        ),
        err(3, "Expected '['")
    );
    assert_eq!(
        error("[gd_scene format=3]\n[resource]\n"),
        err(2, "Unexpected 'resource' tag in a scene file")
    );
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=3]\n[node name=\"A\"]\n"),
        err(2, "Unexpected 'node' tag in a resource file")
    );
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=3]\n[resource]\nx = 1\n[node name=\"A\"]\n"),
        err(4, "Extra tag found when parsing main resource file")
    );
    // Godot fails to load this one without printing why.
    assert_eq!(
        error(
            "[gd_scene format=3]\n[node name=\"A\" type=\"Node\"]\n[connection signal=\"ready\" from=\".\" to=\".\"]\n"
        ),
        err(3, "Missing 'method' field from connection tag")
    );
    assert_eq!(
        error("[gd_scene format=3]\n[node type=\"Node\"]\n"),
        err(2, "Missing 'name' field from node tag")
    );
}

#[test]
fn resource_ids_must_be_declared() {
    assert_eq!(
        error(
            "[gd_scene format=3]\n[node name=\"A\" type=\"Node\"]\nscript = ExtResource(\"9\")\n"
        ),
        // Godot prints "Parse error" for any error in a node.
        err(3, "Can't load cached ext-resource id: 9")
    );
    // Godot fails a condition and prints "Parse Error: .".
    assert_eq!(
        error("[gd_resource type=\"Resource\" format=3]\n\n[resource]\nx = SubResource(\"9\")\n"),
        err(4, "Unknown sub-resource id: 9")
    );
    // A sub-resource can be used in its own properties and after.
    assert_eq!(
        error(
            "[gd_resource type=\"Resource\" format=3]\n[sub_resource type=\"Resource\" id=\"a\"]\nx = SubResource(\"a\")\n[resource]\ny = SubResource(\"a\")\n"
        ),
        None
    );
}

#[test]
fn errors_in_values() {
    let resource = |value: &str| {
        error(&format!(
            "[gd_resource type=\"Resource\" format=3]\n\n[resource]\nx = {value}\n"
        ))
    };
    assert_eq!(resource("[1, 2,"), err(5, "Expected value, got 'EOF'"));
    assert_eq!(resource("[1 2]"), err(4, "Expected ','"));
    assert_eq!(resource("{1 2}"), err(4, "Expected ':'"));
    assert_eq!(resource("{1: 2 3: 4}"), err(4, "Expected '}' or ','"));
    assert_eq!(
        resource("Color(1, 2, 3)"),
        err(4, "Expected 4 arguments for constructor")
    );
    assert_eq!(
        resource("Vector2(1, 2,)"),
        err(4, "Expected float in constructor")
    );
    assert_eq!(
        resource("Vector3i(1 2)"),
        err(4, "Expected ',' or ')' in constructor")
    );
    assert_eq!(
        resource("Banana(1)"),
        err(4, "Unexpected identifier 'Banana'")
    );
    assert_eq!(
        resource("NodePath(1)"),
        err(4, "Expected string as argument for NodePath()")
    );
    assert_eq!(resource("Array[int](1)"), err(4, "Expected '['"));
    assert_eq!(resource("&x"), err(4, "Expected value, got 'ERROR'"));
    assert_eq!(resource("[&x]"), err(4, "Expected '\"' after '&'"));
    assert_eq!(
        resource("[\"a\\u12g4\"]"),
        err(4, "Malformed hex constant in string")
    );
    // As a property's value, Godot drops the tokenizer's message; in an
    // array it keeps it. The string runs to the end of the file, past its
    // last line break.
    assert_eq!(resource("\"abc"), err(5, "Expected value, got 'ERROR'"));
    assert_eq!(resource("[\"abc"), err(5, "Unterminated string"));
    assert_eq!(resource("[-]"), err(4, "Unexpected character"));
}

#[test]
fn godot_s_stream_ends_after_a_token_that_reaches_the_end_of_the_file() {
    let source = "[gd_resource type=\"Resource\" format=3]\n[resource]\nx = [1";
    assert_eq!(error(source), err(3, "Unexpected EOF while parsing array"));
    let source = "[gd_resource type=\"Resource\" format=3]\n[resource]\nx = [1\n";
    assert_eq!(error(source), err(4, "Expected ','"));
}

#[test]
fn a_line_break_read_with_an_error_is_not_counted() {
    // Godot reads the character after a `-` and does not count it as a line.
    let source = "[gd_resource type=\"Resource\" format=3]\n[resource]\nx = [-\n60]\n";
    assert_eq!(error(source), err(3, "Unexpected character"));
}

#[test]
fn text_without_an_equal_sign_at_the_end_is_ignored() {
    let source = "[gd_resource type=\"Resource\" format=3]\n[resource]\nx = 1\ngarbage\n";
    assert_eq!(error(source), None);
}

#[test]
fn config_errors() {
    assert_eq!(
        config_error("[section\n"),
        err(2, "Unexpected EOF while parsing simple tag")
    );
    assert_eq!(
        config_error("[a]\nkey = nope\n"),
        err(2, "Unexpected identifier 'nope'")
    );
}

#[test]
fn after_an_error_the_rest_of_the_file_is_still_in_the_tree() {
    let source = "[gd_scene format=3]\n[node name=\"A\" type=\"Node\"]\nx = Vector2(1\ny = 2\n\n[node name=\"B\" parent=\".\"]\nz = 3\n";
    let tree = parse(source);
    assert_eq!(tree.root().to_string(), source);
    assert_eq!(tree.errors().len(), 1);
    let names: Vec<String> = tree
        .file()
        .sections()
        .filter_map(|section| section.field_str("name"))
        .collect();
    assert_eq!(names, ["A", "B"]);
    let b = tree.file().sections().last().unwrap();
    assert_eq!(b.property("z").unwrap().as_int(), Some(3));
}

#[test]
fn a_byte_order_mark_is_kept() {
    let source = "\u{feff}[gd_resource type=\"Resource\" format=3]\n[resource]\n";
    assert_eq!(error(source), None);
    let tree = parse(source);
    assert_eq!(
        tree.root().first_token().unwrap().kind(),
        ResourceKind::BYTE_ORDER_MARK
    );
}

#[test]
fn raw_values_round_trip() {
    for (i, kind) in ALL.iter().enumerate() {
        assert_eq!(*kind as usize, i);
        assert_eq!(ResourceKind::from_raw(i as u16), Some(*kind));
    }
}
