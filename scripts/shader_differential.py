"""Compare gdsyntax's shader parser with Godot on broken shaders.

Takes `.gdshader` files from the folders given, breaks copies of them in
small random ways (a character deleted, inserted or replaced, a line deleted
or repeated, the file cut short), has Godot compile each copy, and compares
Godot's first error with the one gdsyntax finds.

    python scripts/shader_differential.py ../my-game [more folders...]
        [--count 400] [--seed 1] [--godot godot]
        [--work target/shader-differential]

The copies go in a small project made in the work folder; the folders given
are only read.

What it prints:

- false errors: gdsyntax reports an error where Godot compiles the shader.
  The script fails if there is one.
- other line / other message: both find an error, not the same.
- missed: Godot reports an error gdsyntax does not look for (a type, an
  unknown name...).

Godot compiles a shader at run time only when `shader_type` names a type,
and prints nothing for its preprocessor's errors (it compiles the code as it
is): when gdsyntax reports one of those, the category says so.
"""
import argparse
import random
import re
import shutil
import subprocess
import sys
from collections import Counter
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# No `#` or `@`: a directive turns errors off in gdsyntax, as the code Godot
# compiles is then not the file's.
CHARS = list('{}()[];,.:=+-*/<>!&|?"0123456789aZ_x \n')
BATCH = 80

LOADER = """extends SceneTree
func _init():
\tfor a in FileAccess.get_file_as_string("res://list.txt").split("\\n", false):
\t\tprinterr("@@ ", a)
\t\tvar shader = ResourceLoader.load(a, "", ResourceLoader.CACHE_MODE_IGNORE)
\t\tif shader:
\t\t\tvar material = ShaderMaterial.new()
\t\t\tmaterial.shader = shader
\tquit()
"""

ERROR = re.compile(r"^SHADER ERROR: (.*)$")
AT = re.compile(r"^\s*at: \(null\) \(:(\d+)\)$")
TYPES = {"spatial", "canvas_item", "particles", "sky", "fog", "texture_blit"}


def shader_type(code):
    """`ShaderLanguage::get_shader_type`: Godot compiles a shader at run
    time only when this is a type it knows."""
    i = 0
    while i < len(code):
        if code.startswith("//", i):
            end = code.find("\n", i)
            if end < 0:
                return ""
            i = end + 1
        elif code.startswith("/*", i):
            end = code.find("*/", i + 2)
            if end < 0:
                return ""
            i = end + 2
        elif code[i] in " \t\r\n":
            i += 1
        else:
            break
    reading, current = False, ""
    for c in code[i:]:
        if c == ";":
            break
        if ord(c) <= 32:
            if current:
                if not reading:
                    if current != "shader_type":
                        return ""
                    reading, current = True, ""
                else:
                    return current
        else:
            current += c
    return current if reading else ""


def mutate(text, rng):
    if not text:
        return text
    at = rng.randrange(len(text))
    kind = rng.choice(["delete", "insert", "replace", "drop_line", "repeat_line", "cut"])
    if kind == "delete":
        return text[:at] + text[at + 1 :]
    if kind == "insert":
        return text[:at] + rng.choice(CHARS) + text[at:]
    if kind == "replace":
        return text[:at] + rng.choice(CHARS) + text[at + 1 :]
    lines = text.split("\n")
    line = rng.randrange(len(lines))
    if kind == "drop_line":
        return "\n".join(lines[:line] + lines[line + 1 :])
    if kind == "repeat_line":
        return "\n".join(lines[: line + 1] + lines[line:])
    return text[:at]


def shaders(folders):
    for folder in folders:
        for path in sorted(folder.rglob("*.gdshader")):
            parts = set(path.parts)
            if ".godot" in parts or ".git" in parts:
                continue
            text = path.read_text(encoding="utf-8", errors="replace")
            # Shaders with directives: gdsyntax reports nothing for them.
            if re.search(r"^\s*#", text, re.M):
                continue
            yield path, text


def godot_errors(godot, work, names):
    """The first error Godot prints for each shader: (line, message)."""
    errors = {}
    for start in range(0, len(names), BATCH):
        batch = names[start : start + BATCH]
        (work / "list.txt").write_text("\n".join(f"res://{name}" for name in batch) + "\n")
        try:
            out = subprocess.run(
                [godot, "--headless", "--path", str(work), "-s", "res://load.gd"],
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                errors="replace",
                timeout=300,
            )
            output = out.stdout
        except subprocess.TimeoutExpired as timeout:
            output = timeout.stdout or ""
            if isinstance(output, bytes):
                output = output.decode(errors="replace")
        current, message = None, None
        for line in output.splitlines():
            if line.startswith("@@ "):
                current, message = line[3:].strip(), None
                continue
            match = ERROR.match(line)
            if match:
                message = match.group(1)
                continue
            match = AT.match(line)
            if match and current and message is not None and current not in errors:
                errors[current] = (int(match.group(1)), message)
                message = None
    return errors


def gdsyntax_errors(work, names):
    subprocess.run(
        ["cargo", "build", "-q", "--release", "--example", "shader_errors"],
        cwd=ROOT,
        check=True,
    )
    binary = ROOT / "target" / "release" / "examples" / "shader_errors"
    out = subprocess.run(
        [str(binary), *[str(work / name) for name in names]],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    errors = {}
    for line in out.splitlines():
        path, number, message = line.split("\t")
        if number:
            errors[f"res://{Path(path).name}"] = (int(number), message.replace("\\n", "\n"))
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("folders", type=Path, nargs="+")
    parser.add_argument("--count", type=int, default=400)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--godot", default=shutil.which("godot") or "godot")
    parser.add_argument("--work", type=Path, default=ROOT / "target" / "shader-differential")
    parser.add_argument("--show", type=int, default=15, help="examples shown per category")
    args = parser.parse_args()

    work = args.work.resolve()
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True)
    (work / "project.godot").write_text('config_version=5\n[application]\nconfig/name="differential"\n')
    (work / "load.gd").write_text(LOADER)

    rng = random.Random(args.seed)
    sources = list(shaders(folder.resolve() for folder in args.folders))
    if not sources:
        sys.exit("no shaders without directives in the folders given")
    names, origins, texts = [], {}, {}
    for index in range(args.count):
        source, text = rng.choice(sources)
        # One copy in ten is left as it is: Godot must compile it.
        mutated = text if index % 10 == 0 else mutate(text, rng)
        name = f"m{index}.gdshader"
        (work / name).write_text(mutated, encoding="utf-8")
        names.append(name)
        origins[f"res://{name}"] = source
        texts[f"res://{name}"] = mutated

    godot = godot_errors(args.godot, work, names)
    ours = gdsyntax_errors(work, names)

    results = Counter()
    examples = {}
    for name in names:
        path = f"res://{name}"
        theirs, mine = godot.get(path), ours.get(path)
        if theirs is None and mine is None:
            category = "agree: no error"
        elif theirs is None and shader_type(texts[path]) not in TYPES:
            category = "agree: Godot does not compile it (shader_type)"
        elif mine is not None and mine[1] == "Block comment mismatch":
            category = "agree: preprocessor error, not printed by Godot"
        elif theirs is None:
            category = "FALSE ERROR"
        elif mine is None:
            category = "missed"
        elif theirs[0] != mine[0]:
            category = "other line"
        elif theirs[1] == mine[1]:
            category = "agree: same error"
        else:
            category = "other message"
        results[category] += 1
        examples.setdefault(category, []).append(
            f"  {path} (from {origins[path].name}): Godot {theirs}, gdsyntax {mine}"
        )

    for category, count in sorted(results.items()):
        print(f"{category}: {count}")
        if not category.startswith("agree"):
            for example in examples[category][: args.show]:
                print(example)
    if results["FALSE ERROR"]:
        sys.exit(1)


if __name__ == "__main__":
    main()
