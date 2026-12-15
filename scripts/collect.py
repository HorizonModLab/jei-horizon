"""Build test inputs from neighbouring Horizon projects. Never packaged in the mod."""
from pathlib import Path
import json
root = Path(__file__).resolve().parents[1]
seen = set()
items = {"minecraft:book","minecraft:crafting_table","minecraft:air"}
by_recipe = []
samples = {"#minecraft:planks":["minecraft:oak_planks","minecraft:spruce_planks"],
           "#minecraft:logs":["minecraft:oak_log","minecraft:spruce_log"]}
def alternatives(entry):
    if isinstance(entry, list):
        return [s for child in entry for s in alternatives(child)]
    return samples[entry] if entry.startswith("#") else [entry]
for folder in ["borya","baggage","iron-chests","cobble","twilight"]:
    files = sorted((root.parent/(folder+"-horizon")).glob("data/*/recipe/**/*.json"))
    assert files,folder
    for p in files:
        base=p.parents[1]
        name=base.name+":"+str(p.relative_to(base/"recipe").with_suffix(""))
        assert name not in seen
        seen.add(name)
        v=json.loads(p.read_bytes())
        if "pattern" in v:
            cells=[v["key"][s] for row in v["pattern"] for s in row if s != " "]
        elif "ingredients" in v:
            cells=v["ingredients"]
        else:
            cells=[v["ingredient"]]
        inputs=[alternatives(e) for e in cells]
        items.update(s for cell in inputs for s in cell)
        items.add(v["result"]["id"])
        by_recipe.append(dict(id=name,inputs=inputs,data=v))
(root/"target/fixtures.json").write_text(json.dumps(dict(items=sorted(items),recipes=by_recipe)))
print(len(seen),"recipes from five mods",len(items),"items including test icons")
