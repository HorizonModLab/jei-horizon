![JEI · HorizonModLab](docs/art/cover.png)

# JEI Horizon 0.2.3

[Download 0.2.3](https://github.com/HorizonModLab/jei-horizon/releases/tag/v0.2.3) · [Русский](README.md) · [Report an issue](https://github.com/HorizonModLab/jei-horizon/issues/new/choose) · [All mods](https://github.com/HorizonModLab/horizon-mods)

**Horizon Stable · 13.12.2026 · `7ec3f5b` · Minecraft 26.3**

Keep typing after an empty result. Searches with # and $ check names and namespaces before loading metadata. The + button keeps the recipe open and prompts you to use a crafting table when needed.

An item browser with recipe lookup, uses, history and bookmarks for the survival inventory and crafting table.

The catalog runs only in the survival inventory and crafting table. It indexes items and recipes in batches. Esc goes back, Ctrl + Space toggles bookmarks and Ctrl + Delete clears the search.

## Install on Horizon for Minecraft 26.3

1. Back up your saves and close the game. Download the ZIP from [Releases](https://github.com/HorizonModLab/jei-horizon/releases). Extract the ZIP and keep `jei_horizon.hmod` intact.
2. Place the single `.hmod` in the instance's `horizon-native-mods` directory beside `options.txt`. Remove older copies first. Install the same build on clients and server.
3. Review the native code before allowing the launcher to compile it. Enable the mod in Horizon Launcher. Start with a new test world.

## First steps

Open the survival inventory and search for `minecraft:stick`. Use R over an item to see recipes, U for uses, A for bookmarks and Backspace for history. Filter with `*` to show bookmarks. If the panel is missing, try Ctrl + O and reduce the interface scale.

The creative inventory has a separate built-in panel. Component-specific and machine recipes may be incomplete. The optional `scripts/collect.py` integration fixture expects the other four public mod projects in sibling directories. It is not required for normal builds.

Independently implemented in Rust with interactions inspired by [JEI](https://www.curseforge.com/minecraft/mc-mods/jei) and [NEI](https://www.curseforge.com/minecraft/mc-mods/notenoughitems).

## Build and verification

Use Rust with the 2024 edition, Python 3.11 or newer and `cargo-horizon-mod`. Follow the resource preparation steps above, if applicable. Checked-in assets can be used as supplied.

```sh
cargo horizon-mod check
cargo fmt --check
cargo test --lib --features horizon-mod-api/testing
cargo clippy --all-targets --features horizon-mod-api/testing -- -D warnings
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/jei_horizon.hmod
python3 scripts/bundle.py
```

Select **Stable** in Horizon Launcher. The build identifier is `nightly-2026-12-13-7ec3f5b`. This version targets the official SDK for `7ec3f5b46c2cd06bff377e8080bffef3e7edff19` and Rust 1.99.1. Windows gameplay and dedicated server testing are pending.
