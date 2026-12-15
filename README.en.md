![JEI · HorizonModLab](docs/art/cover.png)

# JEI Horizon 0.2.0

[Download 0.2.0](https://github.com/HorizonModLab/jei-horizon/releases/tag/v0.2.0) · [Русский](README.md) · [Report an issue](https://github.com/HorizonModLab/jei-horizon/issues/new/choose) · [All mods](https://github.com/HorizonModLab/horizon-mods)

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
cargo test --lib
cargo clippy --all-targets -- -D warnings
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/jei_horizon.hmod
python3 scripts/bundle.py
```

The manifest pins Horizon revision `f4216ecd81025f6749d16a7eeee58aed6bc058a5`. The official SDK must be available to use these commands. The first packages were checked on Linux with local tools, with WIT generation and named Unicode lookup for SNBT disabled, and without registry signature verification by the local packager. Windows gameplay and dedicated servers still need testing.
