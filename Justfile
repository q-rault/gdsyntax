set windows-shell := ["powershell.exe", "-NoLogo", "-NoProfile", "-Command"]

test:
    cargo test --quiet

check:
    cargo fmt --all --check
    cargo clippy --all-targets --locked -- -D warnings
    cargo test --locked --quiet

# Compare gdsyntax with the Godot release it follows: `just godot-sync check`,
# or `just godot-sync update [--tag TAG]` to copy a newer one.
[windows]
godot-sync *args:
    python scripts/godot_sync.py {{args}}

[unix]
godot-sync *args:
    python3 scripts/godot_sync.py {{args}}

# Break copies of a project's scenes, resources and config files, and check
# that gdsyntax finds the error Godot finds: `just resource-differential
# --project ../my-game`.
[unix]
resource-differential *args:
    python3 scripts/resource_differential.py {{args}}

[windows]
resource-differential *args:
    python scripts/resource_differential.py {{args}}

# Break copies of the scripts under some folders, and check that gdsyntax
# finds the syntax error Godot finds: `just script-differential ../my-game`.
[unix]
script-differential *args:
    python3 scripts/script_differential.py {{args}}

[windows]
script-differential *args:
    python scripts/script_differential.py {{args}}

# Break copies of the shaders under some folders, and check that gdsyntax
# finds the error Godot finds: `just shader-differential ../my-game`.
[unix]
shader-differential *args:
    python3 scripts/shader_differential.py {{args}}

[windows]
shader-differential *args:
    python scripts/shader_differential.py {{args}}
