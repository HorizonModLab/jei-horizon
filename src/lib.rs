//! JEI Horizon. A local catalogue over Horizon's published recipe snapshot.
//! Only the engine handles grid transfers. No custom inventory protocol.
mod machines;
mod recipes;
mod search;
use mod_api::{
    ClientHost, Hooks, ItemKey, ItemStack, KeyAction, PanelEvent, PanelStyle, Stack, Text,
};
use recipes::{Book, single};
use search::{Entry, Pins, Query};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
const ID: &str = "jei_horizon";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Topic {
    key: ItemKey,
    uses: bool,
    tab: usize,
}
fn allowed(id: &str, menu: Option<&str>) -> bool {
    id == "inventory"
        && matches!(
            menu,
            None | Some("inventory" | "minecraft:inventory" | "minecraft:crafting")
        )
}
fn in_inventory(h: &dyn ClientHost) -> bool {
    h.current_screen()
        .is_some_and(|s| allowed(&s.id, s.menu.as_deref()))
}
#[derive(Default)]
struct Browser {
    shown: bool,
    escape: bool,
    initialized: bool,
    keys: Vec<ItemKey>,
    indexing: Option<recipes::Indexer>,
    pending: Option<(ItemKey, bool)>,
    previous_query: String,
    loaded_pins: bool,
    entries: Vec<Entry>,
    book: Book,
    pins: Pins,
    visible: Vec<ItemKey>,
    history: Vec<Topic>,
    query: String,
    hidden: bool,
    displayed: Vec<usize>,
    tabs: Vec<usize>,
}
fn feedback(h: &mut dyn ClientHost, s: impl Into<String>) {
    let _ = h.show_action_bar(Text::literal(s.into()));
}
// The game fits 16 tabs. A final book advances to the next set in a loop.
fn window(tab: usize, count: usize) -> Vec<usize> {
    if count <= 16 {
        return (0..count).collect();
    }
    let start = tab / 15 * 15;
    (start..(start + 15).min(count))
        .chain([if start + 15 < count { start + 15 } else { 0 }])
        .collect()
}
impl Browser {
    fn hide(&mut self, h: &mut dyn ClientHost) {
        self.escape = false;
        self.pending = None;
        self.history.clear();
        self.tabs.clear();
        self.displayed.clear();
        if self.shown {
            h.panel_recipes(ID, "", vec![], 0, vec![]);
            h.panel_items(ID, vec![]);
            self.shown = false;
        }
    }
    fn tick(&mut self, h: &mut dyn ClientHost, eligible: bool, dirty: bool) {
        if dirty {
            self.hide(h);
            self.initialized = false;
            self.entries.clear();
            self.book = Book::default();
            self.indexing = None;
            self.keys.clear();
        }
        if !eligible || self.hidden {
            self.hide(h);
            return;
        }
        if std::mem::take(&mut self.escape) && self.pending.take().is_none() {
            self.back(h)
        }
        if !self.initialized {
            if !self.loaded_pins {
                self.pins = Pins::load(h);
                self.loaded_pins = true;
            }
            self.keys = h.item_keys();
            self.indexing = Some(recipes::Indexer::new(h));
            self.initialized = true;
        }
        if !self.keys.is_empty() {
            let start = self.keys.len().saturating_sub(256);
            Entry::append(h, &self.keys[start..], &mut self.entries);
            self.keys.truncate(start);
            if !self.keys.is_empty() {
                return;
            }
            Entry::sort(&mut self.entries);
        }
        if !self.shown {
            self.catalogue(h, false);
            h.panel_search(ID, &self.query);
            self.shown = true;
        }
        if let Some(loader) = &mut self.indexing
            && loader.step(h, &mut self.book)
        {
            self.indexing = None;
            if let Some((key, uses)) = self.pending.take() {
                self.open(h, key, uses)
            }
        }
    }
    fn shortcut(&mut self, h: &mut dyn ClientHost, key: &str) {
        match key {
            "key.keyboard.o" => {
                self.hidden = !self.hidden;
                if self.hidden {
                    self.hide(h)
                }
                return;
            }
            "key.keyboard.space" if self.shown => {
                if self.query == "*" {
                    self.query = std::mem::take(&mut self.previous_query);
                } else if self.pins.saved.is_empty() {
                    feedback(h, "Нет закладок. Наведи на предмет и нажми A");
                    return;
                } else {
                    self.previous_query = std::mem::replace(&mut self.query, "*".into());
                }
            }
            "key.keyboard.delete" if self.shown => self.query.clear(),
            _ => return,
        }
        self.catalogue(h, false);
        h.panel_search(ID, &self.query);
    }
    fn catalogue(&mut self, h: &mut dyn ClientHost, editing: bool) {
        self.history.clear();
        self.escape = false;
        self.pending = None;
        self.tabs.clear();
        let closing_recipe = !self.displayed.is_empty();
        let q = Query::parse(&self.query);
        let mut regular = vec![];
        self.visible.clear();
        for entry in &mut self.entries {
            let fav = self.pins.saved.contains(&entry.id);
            if entry.matches(h, &q, fav) {
                if fav {
                    self.visible.push(entry.key);
                } else {
                    regular.push(entry.key);
                }
            }
        }
        self.visible.extend(regular);
        self.visible.truncate(8192);
        // Outside a search callback the engine would remove an empty panel.
        if self.visible.is_empty() && !editing && !self.query.is_empty() {
            self.query.clear();
            self.catalogue(h, false);
            h.panel_search(ID, "");
            return;
        }
        h.panel_style(
            ID,
            PanelStyle::Classic {
                centred_search: false,
                window_width: 0,
            },
        );
        // Clearing both lists drops the panel owner, even during a search callback.
        h.panel_items(ID, self.visible.iter().copied().map(single).collect());
        if closing_recipe {
            self.displayed.clear();
            h.panel_recipes(ID, "", vec![], 0, vec![]);
        }
    }
    fn draw(&mut self, h: &mut dyn ClientHost) {
        let Some(topic) = self.history.last().copied() else {
            self.catalogue(h, false);
            return;
        };
        let groups = self.book.tabs(topic.key, topic.uses);
        let Some(chosen) = groups.get(topic.tab) else {
            self.catalogue(h, false);
            return;
        };
        self.displayed.clone_from(chosen);
        self.tabs = window(topic.tab, groups.len());
        let category =
            |i: usize| recipes::category(h, &self.book.cards[groups[i][0]].kind, topic.key);
        let icons = self
            .tabs
            .iter()
            .enumerate()
            .map(|(i, &t)| {
                if groups.len() > 16 && i + 1 == self.tabs.len() {
                    recipes::category(h, "minecraft:more", topic.key).1
                } else {
                    category(t).1
                }
            })
            .collect();
        let at = self
            .tabs
            .iter()
            .position(|&i| i == topic.tab)
            .unwrap_or_default();
        let label = category(topic.tab).0;
        let name = h.hover_name(&ItemStack::of(topic.key));
        let title = format!(
            "{} · {label} · {name}",
            if topic.uses { "Куда" } else { "Как" }
        );
        let views = chosen
            .iter()
            .map(|&i| self.book.show(i, topic.key))
            .collect();
        h.panel_recipes(ID, &title, icons, at as u32, views);
    }
    fn open(&mut self, h: &mut dyn ClientHost, key: ItemKey, uses: bool) {
        if self.indexing.is_some() {
            self.pending = Some((key, uses));
            feedback(h, "Загружаю рецепты…");
            return;
        }
        if self.book.tabs(key, uses).is_empty() {
            feedback(
                h,
                if uses {
                    "Не найдено применений в рецептах"
                } else {
                    "Нет доступной схемы получения"
                },
            );
            return;
        }
        let topic = Topic { key, uses, tab: 0 };
        if self
            .history
            .last()
            .is_some_and(|t| t.key == key && t.uses == uses)
        {
            return;
        }
        if self.history.len() >= 32 {
            self.history.remove(0);
        }
        self.history.push(topic);
        self.draw(h);
    }
    fn back(&mut self, h: &mut dyn ClientHost) {
        if self.pending.take().is_none() && self.history.pop().is_some() {
            self.draw(h);
        }
    }
    fn event(&mut self, h: &mut dyn ClientHost, e: &PanelEvent) {
        if !self.shown {
            return;
        }
        match e {
            PanelEvent::Search(s) if *s != self.query => {
                self.query.clone_from(s);
                self.catalogue(h, true);
            }
            PanelEvent::Clicked { index, right } if self.history.is_empty() => {
                if let Some(&key) = self.visible.get(*index as usize) {
                    self.open(h, key, *right);
                }
            }
            PanelEvent::SlotClicked { stack, right, .. } => self.open(h, stack.item, *right),
            PanelEvent::Back => self.back(h),
            PanelEvent::Tab(i) => {
                if let Some(&tab) = self.tabs.get(*i as usize)
                    && let Some(topic) = self.history.last_mut()
                {
                    topic.tab = tab;
                    self.draw(h);
                }
            }
            PanelEvent::Action(i) => {
                if let Some(&id) = self.displayed.get(*i as usize)
                    && let Some(c) = self.book.cards.get(id)
                    && c.view.action == Some(true)
                {
                    if c.workbench
                        && !h
                            .current_screen()
                            .is_some_and(|s| s.menu.as_deref() == Some("minecraft:crafting"))
                    {
                        feedback(h, "Для этого рецепта нужен верстак 3×3.");
                        return;
                    }
                    let all = h.modifiers().shift();
                    h.transfer_recipe_id(&c.id, all);
                    self.catalogue(h, false);
                }
            }
            PanelEvent::Key { key, stack } => match key.as_str() {
                "key.keyboard.r" => self.open(h, stack.item, false),
                "key.keyboard.u" => self.open(h, stack.item, true),
                "key.keyboard.a" if h.modifiers().bits == 0 => {
                    let id = stack.item.id(h);
                    let note = self.pins.flip(h, &id);
                    feedback(h, note);
                    if self.history.is_empty() {
                        self.catalogue(h, false);
                    }
                }
                "key.keyboard.c" if h.modifiers().bits == 2 => {
                    let id = stack.item.id(h);
                    if h.set_clipboard_text(&id) {
                        feedback(h, id);
                    }
                }
                "key.keyboard.backspace" => self.back(h),
                _ => (),
            },
            _ => (),
        }
    }
}
#[derive(Default)]
struct Mod {
    client: Mutex<Option<Browser>>,
    dirty: AtomicBool,
}
#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn client_player_logging_in(
        &self,
        _: &mut dyn ClientHost,
        _: &mut mod_api::ClientPlayerLoggingInEvent,
    ) {
        self.dirty.store(false, Ordering::Release);
        let b = Browser::default();
        *self.client.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
    }
    fn client_player_logging_out(
        &self,
        h: &mut dyn ClientHost,
        _: &mut mod_api::ClientPlayerLoggingOutEvent,
    ) {
        let session = self.client.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(mut b) = session {
            b.hide(h)
        }
    }
    fn item_tooltip(&self, h: &dyn ClientHost, e: &mut mod_api::ItemTooltipEvent<'_>) {
        if !in_inventory(h) {
            return;
        }
        let Ok(guard) = self.client.try_lock() else {
            return;
        };
        let Some(b) = guard.as_ref().filter(|v| v.shown && v.indexing.is_none()) else {
            return;
        };
        let k = e.stack.item();
        let (r, u) = b.book.counts(k);
        let mark = if b.pins.saved.contains(&k.id(h)) {
            "★ "
        } else {
            ""
        };
        e.lines.push((
            Text::literal(format!("{mark}R · {r}   U · {u}   A · Закладка")),
            0xff95d9ba,
        ));
        if h.modifiers().shift() {
            e.lines.push((Text::literal(k.id(h)), 0xffabc3e1));
            if let Some(t) = h.item_burn_time(k).filter(|v| *v > 0) {
                e.lines.push((
                    Text::literal(format!("Топливо · {} с", t as f32 / 20.)),
                    0xffffbe80,
                ));
            }
            if let Some(c) = h.item_compost_chance(k).filter(|v| *v > 0.) {
                e.lines.push((
                    Text::literal(format!("Компост · {:.0}%", c * 100.)),
                    0xff93d598,
                ));
            }
        }
    }
    fn panel_event(&self, h: &mut dyn ClientHost, e: &mut mod_api::PanelEventEvent<'_>) {
        if e.mod_id == ID
            && in_inventory(h)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
        {
            b.event(h, e.event);
        }
    }
    fn screen_key_pressed_pre(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::ScreenKeyPressedPreEvent<'_>,
    ) -> mod_api::Flow {
        if e.key == "key.keyboard.escape"
            && allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
            && b.shown
            && (b.pending.is_some() || !b.history.is_empty())
        {
            b.escape = true;
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }
    fn input_key(&self, h: &mut dyn ClientHost, e: &mut mod_api::InputKeyEvent<'_>) {
        if matches!(
            e.key,
            "key.keyboard.o" | "key.keyboard.space" | "key.keyboard.delete"
        ) && e.modifiers & 7 == 2
            && e.action == KeyAction::Press
            && in_inventory(h)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
        {
            b.shortcut(h, e.key);
        }
    }
    fn client_resources_reloaded(
        &self,
        _: &mut dyn ClientHost,
        _: &mut mod_api::ClientResourcesReloadedEvent,
    ) {
        self.dirty.store(true, Ordering::Release);
    }
    fn recipes_received(&self, _: &mut dyn ClientHost, _: &mut mod_api::RecipesReceivedEvent<'_>) {
        self.dirty.store(true, Ordering::Release);
    }
    fn client_tick_post(&self, h: &mut dyn ClientHost, _: &mut mod_api::ClientTickPostEvent) {
        if let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
        {
            let eligible = in_inventory(h);
            b.tick(h, eligible, self.dirty.swap(false, Ordering::AcqRel));
        }
    }
    fn datapack_sync(
        &self,
        h: &mut dyn mod_api::ServerHost,
        e: &mut mod_api::DatapackSyncEvent<'_>,
    ) {
        for ty in h.recipe_types().iter() {
            if !e.recipe_types.contains(ty) {
                e.recipe_types.push(ty.clone());
            }
        }
    }
}
#[test]
fn more_tabs_button_reaches_every_category() {
    for count in [1, 15, 16, 17, 30, 31, 63] {
        let mut seen = std::collections::BTreeSet::new();
        let mut tab = 0;
        loop {
            let indices = window(tab, count);
            assert!(indices.len() <= 16);
            seen.extend(indices.iter().copied());
            if count <= 16 {
                break;
            }
            tab = *indices.last().unwrap();
            if tab == 0 {
                break;
            }
        }
        assert_eq!(seen, (0..count).collect());
    }
}

#[test]
fn containers_never_own_the_catalogue() {
    for menu in [
        "iron_chests:quantum_chest",
        "iron_chests:iron_chest",
        "baggage_horizon:cargo",
        "minecraft:generic_9x3",
        "minecraft:hopper",
    ] {
        assert!(!allowed("inventory", Some(menu)));
    }
    assert!(allowed("inventory", None));
    assert!(allowed("inventory", Some("minecraft:crafting")));
    assert!(!allowed("title", None));
    assert!(!allowed("creative", None));
}
