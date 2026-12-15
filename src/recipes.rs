//! Normalize the game's published recipes. Never assemble stacks for the player.
use super::*;
use mod_api::{
    Host, Ingredient, Recipe, RecipeLayout, RecipeResult, RecipeRule, RecipeTemplate, RecipeView,
};
use std::collections::{BTreeMap, HashMap, HashSet};

pub fn single(item: ItemKey) -> Stack {
    Stack {
        item,
        count: 1,
        components: String::new(),
    }
}
pub(super) fn stack(s: &ItemStack) -> Stack {
    Stack {
        count: s.count(),
        ..single(s.item())
    }
}
pub(super) fn resolve(h: &dyn Host, id: &str) -> Option<ItemKey> {
    h.item_key(&mod_api::Identifier::parse(id).ok()?)
}
pub(super) fn choices(h: &dyn Host, i: &Ingredient) -> Option<Vec<Stack>> {
    // Preserve declared alternatives for simple ingredients. Complex predicates
    // are enumerable only if the engine knows every admissible item.
    let keys =
        if i.rule.is_none() && i.custom.is_none() && i.children.is_none() && !i.order.is_empty() {
            i.order
                .iter()
                .filter_map(|s| resolve(h, s))
                .collect::<Vec<_>>()
        } else {
            let mut keys = i.item_keys(h).ok()?.to_vec();
            keys.sort_by_cached_key(|k| k.id(h));
            keys
        };
    (!keys.is_empty()).then(|| keys.into_iter().map(single).collect())
}
fn grid<T>(rows: &[&str], values: Vec<Vec<T>>) -> Option<(u32, u32, Vec<Vec<T>>)> {
    let cells: Vec<Vec<_>> = rows.iter().map(|s| s.chars().collect()).collect();
    let w = cells.first()?.len();
    if !(1..=3).contains(&w) || cells.len() > 3 || cells.iter().any(|r| r.len() != w) {
        return None;
    }
    let mut values = values.into_iter();
    let mut slots = vec![];
    for c in cells.iter().flatten() {
        slots.push(if *c == ' ' { vec![] } else { values.next()? });
    }
    if values.next().is_some() || slots.iter().all(Vec::is_empty) {
        return None;
    }
    Some((w as u32, rows.len() as u32, slots))
}
fn preview(h: &dyn Host, t: &RecipeTemplate, base: &[Stack]) -> Option<Vec<Stack>> {
    match &t.item {
        Some(id) => Some(vec![Stack {
            count: t.count.clamp(1, 99),
            ..single(resolve(h, id)?)
        }]),
        None => Some(base.to_vec()),
    }
}
pub struct Card {
    pub workbench: bool,
    pub id: String,
    pub kind: String,
    pub view: RecipeView,
}
fn display(layout: RecipeLayout, slots: Vec<Vec<Stack>>, out: Vec<Stack>) -> RecipeView {
    RecipeView::new(layout, slots, vec![RecipeResult::new(out)])
}
fn raw(h: &dyn Host, r: &Recipe) -> Option<RecipeView> {
    // Opt into the common JSON shape only. Never guess machine-specific costs.
    let v = &r.json;
    let input = if let Some(list) = v.get("ingredients").and_then(|v| v.as_array()) {
        list.iter().collect::<Vec<_>>()
    } else {
        vec![v.get("ingredient")?]
    };
    if input.is_empty() || input.len() > 9 || v.get("fluid").is_some() || v.get("energy").is_some()
    {
        return None;
    }
    let slots = input
        .into_iter()
        .map(|v| choices(h, &h.recipe_ingredient(&v.to_string()).ok()??))
        .collect::<Option<Vec<_>>>()?;
    let result = h.recipe_result(&v.get("result")?.to_string()).ok()??;
    let mut view = display(RecipeLayout::Grid, slots, vec![stack(&result)]);
    view.width = 3;
    view.height = view.slots.len().div_ceil(3) as u32;
    view.note = "Схема мода".into();
    Some(view)
}
fn parse(h: &dyn Host, r: &Recipe) -> Option<Card> {
    use RecipeLayout::*;
    use RecipeRule::*;
    let input = |i: &Ingredient| choices(h, i);
    let mut view = match &r.rule {
        Some(Stonecutting { input: i, result }) => {
            display(Single, vec![input(i)?], vec![stack(result)])
        }
        Some(SmithingTransform {
            template,
            base,
            addition,
            result,
        }) => {
            let base = input(base)?;
            let out = preview(h, result, &base)?;
            let opt = |v: &Option<Ingredient>| match v {
                Some(i) => input(i),
                None => Some(vec![]),
            };
            display(Smithing, vec![opt(template)?, base, opt(addition)?], out)
        }
        Some(SmithingTrim {
            template,
            base,
            addition,
            ..
        }) => {
            let base = input(base)?;
            display(
                Smithing,
                vec![input(template)?, base.clone(), input(addition)?],
                base,
            )
        }
        Some(
            Dye {
                target: a,
                dye: b,
                result,
            }
            | Imbue {
                source: a,
                material: b,
                result,
            }
            | ShieldDecoration {
                target: a,
                banner: b,
                result,
            }
            | Transmute {
                input: a,
                material: b,
                min: 1,
                result,
                ..
            }
            | BookCloning {
                source: a,
                material: b,
                min: 1,
                result,
                ..
            },
        ) => {
            let a = input(a)?;
            let out = preview(h, result, &a)?;
            let mut view = display(Grid, vec![a, input(b)?], out);
            view.width = 2;
            view
        }
        Some(MapExtending {
            map,
            material,
            result,
        }) => {
            let center = input(map)?;
            let mut slots = vec![input(material)?; 9];
            slots[4] = center.clone();
            let mut view = display(Grid, slots, preview(h, result, &center)?);
            view.width = 3;
            view.height = 3;
            view
        }
        Some(DecoratedPot {
            back,
            left,
            right,
            front,
            result,
        }) => {
            let mut view = display(
                Grid,
                vec![
                    vec![],
                    input(back)?,
                    vec![],
                    input(left)?,
                    vec![],
                    input(right)?,
                    vec![],
                    input(front)?,
                    vec![],
                ],
                preview(h, result, &[])?,
            );
            view.width = 3;
            view.height = 3;
            view
        }
        Some(_) => return None,
        None if r.results.is_empty() || r.ingredients.is_empty() => raw(h, r)?,
        None => {
            let slots = r
                .ingredients
                .iter()
                .map(input)
                .collect::<Option<Vec<_>>>()?;
            if slots.len() > 9 || r.results.len() > 4 {
                return None;
            }
            let out = r
                .results
                .iter()
                .map(|s| RecipeResult::new(vec![stack(s)]))
                .collect();
            let mut view = RecipeView::new(Grid, slots, out);
            if let Some(rows) = r.json.get("pattern").and_then(|v| v.as_array()) {
                let pattern = rows
                    .iter()
                    .map(|v| v.as_str())
                    .collect::<Option<Vec<_>>>()?;
                (view.width, view.height, view.slots) = grid(&pattern, view.slots)?;
            } else if r.cooking_time.is_some()
                || matches!(
                    r.kind.as_str(),
                    "minecraft:smelting"
                        | "minecraft:smoking"
                        | "minecraft:blasting"
                        | "minecraft:campfire_cooking"
                )
            {
                view.layout = Cooking;
                view.note = match (r.cooking_time, r.experience) {
                    (Some(t), Some(x)) => format!("{} с · {x} XP", t as f32 / 20.),
                    (Some(t), None) => format!("{} с", t as f32 / 20.),
                    _ => String::new(),
                };
            } else {
                view.width = 3;
                view.height = view.slots.len().div_ceil(3) as u32;
                view.note = "Без формы".into();
            }
            if r.kind == "minecraft:crafting"
                && r.results
                    .iter()
                    .all(|s| s.components().is_none() && s.damage() == 0)
            {
                view.action = Some(true);
            }
            if r.results
                .iter()
                .any(|s| s.components().is_some() || s.damage() != 0)
            {
                view.note = "Есть свойства".into();
            }
            view
        }
    };
    if r.rule.is_some() && !matches!(r.rule, Some(Stonecutting { .. })) {
        view.note = "Зависит от входа".into();
    }
    if view.results.iter().any(|r| r.stacks.is_empty()) {
        return None;
    }
    Some(Card {
        workbench: r.kind == "minecraft:crafting"
            && if r.json.get("pattern").is_some() {
                view.width > 2 || view.height > 2
            } else {
                view.slots.len() > 4
            },
        id: r.id.clone(),
        kind: r.kind.clone(),
        view,
    })
}
#[derive(Default)]
pub struct Book {
    pub cards: Vec<Card>,
    made: HashMap<ItemKey, Vec<usize>>,
    used: HashMap<ItemKey, Vec<usize>>,
}
fn prioritize(slot: &mut Vec<Stack>, focus: ItemKey) {
    if let Some(i) = slot.iter().position(|v| v.item == focus) {
        slot.swap(0, i);
    }
    slot.truncate(64);
}
#[derive(Default)]
pub struct Indexer {
    kinds: std::collections::VecDeque<String>,
    records: std::sync::Arc<[Recipe]>,
    offset: usize,
    declared: HashSet<String>,
}
impl Indexer {
    pub fn new(h: &dyn ClientHost) -> Self {
        Self {
            kinds: h.recipe_types().iter().cloned().collect(),
            ..Self::default()
        }
    }
    pub fn step(&mut self, h: &mut dyn ClientHost, book: &mut Book) -> bool {
        if self.offset == self.records.len() {
            let Some(kind) = self.kinds.pop_front() else {
                return true;
            };
            self.records = h.recipes_of_type(&kind);
            self.offset = 0;
            let records = &self.records;
            let mut declared = HashSet::new();
            if !kind.starts_with("minecraft:")
                && let Some(category) = h.recipe_book_category(&kind)
            {
                let active: HashSet<_> = records.iter().map(|r| r.id.as_str()).collect();
                for entry in category.displays {
                    if !active.contains(entry.recipe.as_str()) {
                        continue;
                    }
                    for d in &entry.displays {
                        if let Some(view) = super::machines::view(h, d, entry.placement.as_ref()) {
                            declared.insert(entry.recipe.clone());
                            book.add(Card {
                                workbench: false,
                                id: entry.recipe.clone(),
                                kind: kind.clone(),
                                view,
                            });
                        }
                    }
                }
            }

            self.declared = declared;
        }
        let end = (self.offset + 128).min(self.records.len());
        for r in &self.records[self.offset..end] {
            if !self.declared.contains(&r.id)
                && let Some(c) = parse(h, r)
            {
                book.add(c);
            }
        }
        self.offset = end;
        end == self.records.len() && self.kinds.is_empty()
    }
}
impl Book {
    fn add(&mut self, c: Card) {
        let index = self.cards.len();
        for (map, items) in [
            (
                &mut self.used,
                c.view
                    .slots
                    .iter()
                    .flatten()
                    .map(|v| v.item)
                    .collect::<HashSet<_>>(),
            ),
            (
                &mut self.made,
                c.view
                    .results
                    .iter()
                    .flat_map(|r| &r.stacks)
                    .map(|v| v.item)
                    .collect(),
            ),
        ] {
            for key in items {
                map.entry(key).or_default().push(index);
            }
        }
        self.cards.push(c);
    }
    pub fn tabs(&self, focus: ItemKey, uses: bool) -> Vec<Vec<usize>> {
        let mut kinds = BTreeMap::<&str, Vec<usize>>::new();
        let index = if uses { &self.used } else { &self.made };
        for &i in index.get(&focus).into_iter().flatten() {
            kinds.entry(&self.cards[i].kind).or_default().push(i);
        }
        let mut ordered = kinds.into_iter().collect::<Vec<_>>();
        ordered.sort_by_key(|(k, _)| *k != "minecraft:crafting");
        ordered
            .into_iter()
            .flat_map(|(_, ids)| ids.chunks(256).map(<[usize]>::to_vec).collect::<Vec<_>>())
            .collect()
    }
    pub fn show(&self, index: usize, focus: ItemKey) -> RecipeView {
        let mut v = self.cards[index].view.clone();
        for slot in v
            .slots
            .iter_mut()
            .chain(v.results.iter_mut().map(|r| &mut r.stacks))
        {
            prioritize(slot, focus);
        }
        v
    }
}
pub fn category(h: &dyn Host, kind: &str, focus: ItemKey) -> (String, Stack) {
    let (label, icon) = match kind {
        "minecraft:crafting" => ("Верстак", "minecraft:crafting_table"),
        "minecraft:smelting" => ("Печь", "minecraft:furnace"),
        "minecraft:blasting" => ("Плавка", "minecraft:blast_furnace"),
        "minecraft:smoking" => ("Копчение", "minecraft:smoker"),
        "minecraft:campfire_cooking" => ("Костёр", "minecraft:campfire"),
        "minecraft:stonecutting" => ("Камнерез", "minecraft:stonecutter"),
        "minecraft:smithing" => ("Кузница", "minecraft:smithing_table"),
        _ => (kind, "minecraft:book"),
    };
    (label.into(), single(resolve(h, icon).unwrap_or(focus)))
}
impl Book {
    pub fn counts(&self, key: ItemKey) -> (usize, usize) {
        (
            self.made.get(&key).map_or(0, Vec::len),
            self.used.get(&key).map_or(0, Vec::len),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use mod_api::{serde_json::json, testing::FakeHost};
    use std::sync::Arc;
    fn world() -> FakeHost {
        let mut h = FakeHost::new();
        h.registries
            .resolve_items(
                [
                    "minecraft:paper",
                    "minecraft:compass",
                    "minecraft:glowstone_dust",
                    "twilight_horizon:atlas",
                    "minecraft:oak_planks",
                    "minecraft:spruce_planks",
                    "minecraft:stick",
                ]
                .map(|s| mod_api::Identifier::parse(s).unwrap()),
            )
            .unwrap();
        h
    }
    fn ing(id: &str) -> Ingredient {
        Ingredient::of(vec![id.into()])
    }
    #[test]
    fn shapeless_workbench_depends_on_count_not_preview_width() {
        let h = world();
        let mut r = Recipe::new("test:paper", "minecraft:crafting", Arc::new(json!({})));
        r.results
            .push(ItemStack::of(resolve(&h, "minecraft:paper").unwrap()));
        for n in 1..=9 {
            r.ingredients.push(ing("minecraft:paper"));
            assert_eq!(parse(&h, &r).unwrap().workbench, n > 4);
        }
    }
    #[test]
    fn shaped_cells_do_not_collapse() {
        let h = world();
        let paper = resolve(&h, "minecraft:paper").unwrap();
        let atlas = resolve(&h, "twilight_horizon:atlas").unwrap();
        let mut r = Recipe::new(
            "twilight_horizon:atlas",
            "minecraft:crafting",
            Arc::new(json!({"pattern":[" P ","FCF"," P "]})),
        );
        let p = ing("minecraft:paper");
        let f = ing("minecraft:glowstone_dust");
        r.ingredients = vec![p.clone(), f.clone(), ing("minecraft:compass"), f, p];
        r.results.push(ItemStack::of(atlas));
        let c = parse(&h, &r).unwrap();
        assert!(c.workbench);
        assert_eq!((c.view.width, c.view.height), (3, 3));
        assert_eq!(c.view.action, Some(true));
        assert_eq!(c.view.slots[1][0].item, paper);
        assert!(c.view.slots[0].is_empty() && c.view.slots[8].is_empty());
        let mut book = Book::default();
        book.add(c);
        assert_eq!(book.counts(atlas), (1, 0));
        assert_eq!(book.counts(paper), (0, 1));
        assert_eq!(book.tabs(paper, true), book.tabs(atlas, false));
    }
    #[test]
    fn invalid_shapes_have_no_transfer() {
        for rows in [&["X ", "XX"][..], &["XXXX"], &["X", "XX"], &["  "], &[]] {
            assert!(grid(rows, vec![vec![1]]).is_none());
        }
        assert!(grid(&["X"], vec![vec![1], vec![2]]).is_none());
    }
    #[test]
    fn choices_are_indexed_once_and_selected_first() {
        let h = world();
        let alt = resolve(&h, "minecraft:spruce_planks").unwrap();
        let stick = resolve(&h, "minecraft:stick").unwrap();
        let mut r = Recipe::new(
            "minecraft:stick",
            "minecraft:crafting",
            Arc::new(json!({"pattern":["W","W"]})),
        );
        r.ingredients = vec![
            Ingredient::of(vec![
                "minecraft:oak_planks".into(),
                "minecraft:spruce_planks".into()
            ]);
            2
        ];
        r.results.push(ItemStack::new(stick, 4).unwrap());
        let mut book = Book::default();
        book.add(parse(&h, &r).unwrap());
        assert_eq!(book.counts(alt), (0, 1));
        let v = book.show(0, alt);
        assert_eq!(v.slots[0][0].item, alt);
        assert_eq!(v.results[0].stacks[0].count, 4);
        assert_eq!((v.width, v.height), (1, 2));
    }
    #[test]
    fn oversized_tag_keeps_focus() {
        let h = world();
        let mut v = vec![single(resolve(&h, "minecraft:paper").unwrap()); 72];
        let k = resolve(&h, "minecraft:stick").unwrap();
        v.push(single(k));
        prioritize(&mut v, k);
        assert_eq!(v.len(), 64);
        assert_eq!(v[0].item, k);
    }
    #[test]
    fn furnace_stonecutter_and_smithing_are_not_grids() {
        let h = world();
        let item = resolve(&h, "minecraft:stick").unwrap();
        let mut r = Recipe::new("test:oven", "minecraft:smelting", Arc::new(json!({})));
        r.ingredients.push(ing("minecraft:paper"));
        r.results.push(ItemStack::of(item));
        r.cooking_time = Some(100);
        r.experience = Some(0.5);
        let v = parse(&h, &r).unwrap().view;
        assert_eq!(v.layout, RecipeLayout::Cooking);
        assert_eq!(v.note, "5 с · 0.5 XP");
        assert_eq!(v.action, None);
        r.ingredients.clear();
        r.results.clear();
        r.rule = Some(RecipeRule::Stonecutting {
            input: ing("minecraft:paper"),
            result: ItemStack::of(item),
        });
        assert_eq!(parse(&h, &r).unwrap().view.layout, RecipeLayout::Single);
        r.rule = Some(RecipeRule::SmithingTransform {
            template: None,
            base: ing("minecraft:paper"),
            addition: Some(ing("minecraft:stick")),
            result: RecipeTemplate::new(Some("twilight_horizon:atlas".into()), 1, None),
        });
        let v = parse(&h, &r).unwrap().view;
        assert!(v.slots[0].is_empty());
        assert_eq!(v.slots[2][0].item, item);
        assert_eq!(v.layout, RecipeLayout::Smithing);
        assert_eq!(v.action, None);
        r.rule = Some(RecipeRule::RepairItem);
        assert!(parse(&h, &r).is_none());
    }
    #[test]
    fn split_tabs_preserve_all_recipes() {
        let h = world();
        let mut b = Book::default();
        let k = resolve(&h, "minecraft:paper").unwrap();
        for n in 0..522 {
            b.add(Card {
                workbench: false,
                id: n.to_string(),
                kind: "test:machine".into(),
                view: display(RecipeLayout::Single, vec![vec![single(k)]], vec![single(k)]),
            });
        }
        let groups = b.tabs(k, true);
        assert_eq!(
            groups.iter().map(Vec::len).collect::<Vec<_>>(),
            [256, 256, 10]
        );
        assert_eq!(groups.concat(), (0..522).collect::<Vec<_>>());
    }
}
