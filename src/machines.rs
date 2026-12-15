//! Use the other mod's declared recipe book displays, when available. A display
//! may describe output choices, but it does not by itself authorize a transfer.
use super::recipes::{choices, resolve, single, stack};
use mod_api::{
    Host, PlacementInfo, RecipeBookDisplay as Layout, RecipeLayout, RecipeResult,
    RecipeSlotDisplay as Slot, RecipeView, Stack,
};
fn candidates(h: &dyn Host, s: &Slot) -> Option<Vec<Stack>> {
    match s {
        Slot::Empty => Some(vec![]),
        Slot::Item { 0: id, .. } => Some(vec![single(resolve(h, id)?)]),
        Slot::ItemStack { 0: s, .. } => Some(vec![stack(s)]),
        Slot::Tag(id) => {
            let t = h.tags();
            let key = t.key(&mod_api::Identifier::parse(id.trim_start_matches('#')).ok()?)?;
            let items = t.items(key)?;
            (!items.is_empty()).then(|| items.into_iter().map(single).collect())
        }
        Slot::WithRemainder { input, .. } => candidates(h, input),
        Slot::Composite(slots) => {
            let mut list = Vec::new();
            for s in slots {
                list.extend(candidates(h, s)?);
            }
            (!list.is_empty()).then_some(list)
        }
        _ => None,
    }
}
pub fn view(h: &dyn Host, d: &Layout, placement: Option<&PlacementInfo>) -> Option<RecipeView> {
    let (layout, w, height, inputs, output, note) = match d {
        Layout::Shaped {
            width,
            height,
            ingredients,
            result,
            ..
        } => {
            if !(1..=3).contains(width)
                || !(1..=3).contains(height)
                || ingredients.len() != (*width * *height) as usize
            {
                return None;
            }
            (
                RecipeLayout::Grid,
                *width,
                *height,
                ingredients.iter().collect(),
                result,
                "".into(),
            )
        }
        Layout::Shapeless {
            ingredients,
            result,
            ..
        } => {
            if ingredients.is_empty() || ingredients.len() > 9 {
                return None;
            }
            (
                RecipeLayout::Grid,
                3,
                ingredients.len().div_ceil(3) as u32,
                ingredients.iter().collect(),
                result,
                "Без формы".into(),
            )
        }
        Layout::Furnace {
            ingredient,
            result,
            duration,
            experience,
            ..
        } => (
            RecipeLayout::Cooking,
            1,
            1,
            vec![ingredient],
            result,
            format!("{} с · {experience} XP", *duration as f32 / 20.),
        ),
        Layout::Smithing {
            template,
            base,
            addition,
            result,
            ..
        } => (
            RecipeLayout::Smithing,
            1,
            1,
            vec![template, base, addition],
            result,
            String::new(),
        ),
        Layout::Stonecutter { input, result, .. } => (
            RecipeLayout::Single,
            1,
            1,
            vec![input],
            result,
            String::new(),
        ),
    };
    let out = candidates(h, output)?;
    if out.is_empty() {
        return None;
    }
    let slots = inputs
        .iter()
        .map(|s| candidates(h, s))
        .collect::<Option<Vec<_>>>()?;
    let mut v = RecipeView::new(layout, slots, vec![RecipeResult::new(out)]);
    v.width = w;
    v.height = height;
    v.note = note;
    if let Some(p) = placement.filter(|p| !p.cells.is_empty() && p.cells.len() == v.slots.len()) {
        // An output rendering with different symbolic inputs must stay read-only.
        let compatible = p
            .cells
            .iter()
            .zip(&v.slots)
            .all(|(cell, shown)| match cell {
                None => shown.is_empty(),
                Some(ing) => choices(h, ing).is_some_and(|allowed| {
                    !shown.is_empty()
                        && shown
                            .iter()
                            .all(|s| allowed.iter().any(|a| a.item == s.item))
                }),
            });
        if compatible
            && p.shape
                .is_none_or(|[x, y]| (u32::from(x), u32::from(y)) == (w, height))
        {
            v.action = Some(true);
        }
    }
    Some(v)
}
#[test]
fn station_needs_matching_placement() {
    use mod_api::Ingredient;
    let mut h = mod_api::testing::FakeHost::new();
    h.registries
        .resolve_items(
            ["minecraft:iron_ore", "minecraft:iron_ingot"]
                .map(|s| mod_api::Identifier::parse(s).unwrap()),
        )
        .unwrap();
    let icon = Slot::Item;
    let d = Layout::Furnace {
        ingredient: icon("minecraft:iron_ore".into()),
        fuel: Slot::AnyFuel,
        result: icon("minecraft:iron_ingot".into()),
        station: Slot::Empty,
        duration: 200,
        experience: 0.7,
    };
    let mut p = PlacementInfo {
        cells: vec![Some(Ingredient::of(vec!["minecraft:iron_ore".into()]))],
        shape: None,
    };
    assert_eq!(view(&h, &d, None).unwrap().action, None);
    assert_eq!(view(&h, &d, Some(&p)).unwrap().action, Some(true));
    p.cells[0] = None;
    assert_eq!(view(&h, &d, Some(&p)).unwrap().action, None);
}
