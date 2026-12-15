"""Verify the Horizon package against the working tree and build the install zip."""
from pathlib import Path
import hashlib
import json
import tomllib
from zipfile import ZipFile, ZIP_DEFLATED

root = Path(__file__).resolve().parents[1]
manifest = tomllib.loads((root / "horizon-mod.toml").read_text())
version = manifest["version"]
assert version == tomllib.loads((root / "Cargo.toml").read_text())["package"]["version"]
key = manifest["id"]
assert key == "jei_horizon"
out = root / "target/horizon-mod"
mod = out / f"{key}.hmod"
with ZipFile(mod) as z:
    assert z.testzip() is None
    uses = json.loads(z.read("uses.json"))
    assert uses["schema"] == 1 and uses["made_for"] == manifest["native"]["horizon"]
    assert uses["entries"] and all(e["hash"] for e in uses["entries"])
    assert len({e["id"] for e in uses["entries"]}) == len(uses["entries"])
    files = {"Cargo.toml","horizon-mod.toml","README.md","README.en.md","uses.json"}
    files.update(p.relative_to(root).as_posix() for p in (root / "src").rglob("*.rs"))
    if "Cargo.lock" in z.namelist():
        files.add("Cargo.lock")
    assert set(z.namelist()) == files and len(z.namelist()) == len(files), set(z.namelist()) ^ files
    for name in files:
        if name != "uses.json":
            assert z.read(name) == (root / name).read_bytes(), name
    ids = {e["id"] for e in uses["entries"]}
    for hook in ("panel_event","datapack_sync","client_player_logging_in","client_player_logging_out","recipes_received","item_tooltip","input_key","client_resources_reloaded","client_tick_post"):
        assert "hook:"+hook in ids, hook
dest = out / f"JEI-Horizon-{version}-Windows.zip"
with ZipFile(dest,"w",compression=ZIP_DEFLATED) as z:
    z.write(mod,mod.name)
    z.write(root / "README.md","README-RU.md")
with ZipFile(dest) as z:
    assert z.testzip() is None and z.read(mod.name) == mod.read_bytes()
print(hashlib.sha256(dest.read_bytes()).hexdigest(),dest)
