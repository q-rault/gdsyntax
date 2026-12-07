"""Compare gdsyntax's resource parser with Godot on broken scenes.

Takes the scenes, resources and config files (`project.godot`, `.import`)
of a Godot project, breaks copies of them in
small random ways (a character deleted, inserted or replaced, a line deleted
or repeated, the file cut short), loads each copy with Godot, and compares
Godot's first error with the one gdsyntax finds.

    python scripts/resource_differential.py --project ../my-game [--count 400]
        [--seed 1] [--godot godot] [--work target/resource-differential]

The project is copied to the work folder first, so its own files are never
touched; the copies go in `__mut/` there.

What it prints:

- false errors: gdsyntax reports an error where Godot loads the file. The
  script fails if there is one.
- other line / other message: both find an error, not the same.
- missed: Godot reports an error gdsyntax does not look for (a missing
  file, a class that does not exist...).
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
CHARS = list('[]{}()=",:.&#;-_ \n0123456789aZ/\\')
BATCH = 60

LOADER = """extends SceneTree
func _init():
\tfor a in FileAccess.get_file_as_string("res://__mut/list.txt").split("\\n", false):
\t\tprint("@@ ", a)
\t\tif a.ends_with(".cfg"):
\t\t\tConfigFile.new().load(a)
\t\telse:
\t\t\tResourceLoader.load(a, "", ResourceLoader.CACHE_MODE_IGNORE)
\tquit()
"""

FIRST = re.compile(r"^ERROR: (res://\S+?):(\d+) - Parse Error: (.*)\.$")
# ConfigFile counts lines from 0.
CONFIG = re.compile(r"^ERROR: ConfigFile parse error at (res://\S+?):(\d+): (.*)\.$")
FAILED = re.compile(r"^ERROR: Failed loading resource: (res://\S+?)\.$")
LOST = re.compile(r"^ERROR: Parse Error: (.*)\. \[Resource file (res://\S+?):(\d+)\]$")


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


def project_files(project):
    nested = {
        path.parent
        for path in project.rglob("project.godot")
        if path.parent != project
    }
    for path in sorted(project.rglob("*")):
        if path.suffix not in (".tscn", ".tres", ".import") and path.name != "project.godot":
            continue
        parts = set(path.relative_to(project).parts)
        if ".godot" in parts or ".git" in parts or "__mut" in parts:
            continue
        if any(folder in path.parents for folder in nested):
            continue
        yield path


def godot_errors(godot, work, names):
    """The first parse error Godot prints for each file: (line, message)."""
    errors = {}
    for start in range(0, len(names), BATCH):
        batch = names[start : start + BATCH]
        (work / "__mut" / "list.txt").write_text(
            "\n".join(f"res://__mut/{name}" for name in batch) + "\n"
        )
        try:
            out = subprocess.run(
                [godot, "--headless", "--path", str(work), "-s", "res://__mut/load.gd"],
                # One stream, so errors stay after the file they are about.
                stdout=subprocess.PIPE,
                stderr=subprocess.STDOUT,
                text=True,
                errors="replace",
                timeout=120,
            )
            output = out.stdout
        except subprocess.TimeoutExpired as timeout:
            output = timeout.stdout or ""
            if isinstance(output, bytes):
                output = output.decode(errors="replace")
        current = None
        for line in output.splitlines():
            if line.startswith("@@ "):
                current = line[3:].strip()
                continue
            match = FAILED.match(line)
            if match:
                # Godot can fail without saying why: a connection without
                # its method, for one.
                errors.setdefault(match.group(1), (None, ""))
                continue
            match = FIRST.match(line)
            config = CONFIG.match(line)
            if match:
                path, number, message = match.group(1), int(match.group(2)), match.group(3)
            elif config:
                path, number, message = config.group(1), int(config.group(2)) + 1, config.group(3)
            else:
                match = LOST.match(line)
                if not match:
                    continue
                # In a node's properties Godot prints the error code's name
                # ("Parse error", "File corrupt"), not the message: only the
                # line can be compared.
                message, path, number = "", match.group(2), int(match.group(3))
            if path == current and path not in errors:
                errors[path] = (number, message)
    return errors


def gdsyntax_errors(work, names):
    subprocess.run(
        ["cargo", "build", "-q", "--release", "--example", "resource_errors"],
        cwd=ROOT,
        check=True,
    )
    binary = ROOT / "target" / "release" / "examples" / "resource_errors"
    out = subprocess.run(
        [str(binary), *[str(work / "__mut" / name) for name in names]],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    errors = {}
    for line in out.splitlines():
        path, number, message = line.split("\t")
        name = Path(path).name
        if number:
            errors[f"res://__mut/{name}"] = (int(number), message)
    return errors


def main():
    parser = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    parser.add_argument("--project", type=Path, required=True)
    parser.add_argument("--count", type=int, default=400)
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--godot", default=shutil.which("godot") or "godot")
    parser.add_argument("--work", type=Path, default=ROOT / "target" / "resource-differential")
    parser.add_argument("--show", type=int, default=15, help="examples shown per category")
    args = parser.parse_args()

    project = args.project.resolve()
    work = args.work.resolve()
    if work.exists():
        shutil.rmtree(work)
    shutil.copytree(project, work, symlinks=True, ignore=shutil.ignore_patterns(".git"))
    (work / "__mut").mkdir()
    (work / "__mut" / "load.gd").write_text(LOADER)

    rng = random.Random(args.seed)
    sources = list(project_files(project))
    if not sources:
        sys.exit(f"no scenes, resources or config files in {project}")
    names, origins = [], {}
    for index in range(args.count):
        source = rng.choice(sources)
        text = source.read_text(encoding="utf-8")
        # One copy in ten is left as it is: Godot must load it.
        mutated = text if index % 10 == 0 else mutate(text, rng)
        suffix = source.suffix if source.suffix in (".tscn", ".tres") else ".cfg"
        name = f"m{index}{suffix}"
        (work / "__mut" / name).write_text(mutated, encoding="utf-8")
        names.append(name)
        origins[f"res://__mut/{name}"] = source.relative_to(project)

    godot = godot_errors(args.godot, work, names)
    ours = gdsyntax_errors(work, names)

    results = Counter()
    examples = {}
    for name in names:
        path = f"res://__mut/{name}"
        theirs, mine = godot.get(path), ours.get(path)
        if theirs is None and mine is None:
            category = "agree: no error"
        elif theirs is None:
            category = "FALSE ERROR"
        elif mine is None:
            category = "missed"
        elif theirs[0] is None:
            category = "agree: Godot fails without a message"
        elif theirs[0] != mine[0]:
            category = "other line"
        elif theirs[1] in ("", mine[1]):
            category = "agree: same error"
        else:
            category = "other message"
        results[category] += 1
        examples.setdefault(category, []).append(
            f"  {path} (from {origins[path]}): Godot {theirs}, gdsyntax {mine}"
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
