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
struct Browser {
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
    fn connect(h: &mut dyn ClientHost) -> Self {
        let mut b = Self {
            entries: vec![],
            book: Book::default(),
            pins: Pins::load(h),
            visible: vec![],
            history: vec![],
            query: String::new(),
            hidden: false,
            displayed: vec![],
            tabs: vec![],
        };
        b.reload(h);
        h.panel_search(ID, "");
        b
    }
    fn reload(&mut self, h: &mut dyn ClientHost) {
        self.history.clear();
        self.entries = Entry::load(h);
        self.book = Book::load(h);
        if !self.hidden {
            self.catalogue(h, false);
        }
    }
    fn catalogue(&mut self, h: &mut dyn ClientHost, editing: bool) {
        self.history.clear();
        self.tabs.clear();
        self.displayed.clear();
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
                centred_search: true,
                window_width: 0,
            },
        );
        h.panel_recipes(ID, "", vec![], 0, vec![]);
        h.panel_items(ID, self.visible.iter().copied().map(single).collect());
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
        if self.history.pop().is_some() {
            self.draw(h);
        }
    }
    fn toggle(&mut self, h: &mut dyn ClientHost) {
        self.hidden = !self.hidden;
        if self.hidden {
            h.panel_recipes(ID, "", vec![], 0, vec![]);
            h.panel_items(ID, vec![]);
        } else {
            self.catalogue(h, false);
            h.panel_search(ID, &self.query);
        }
    }
    fn event(&mut self, h: &mut dyn ClientHost, e: &PanelEvent) {
        if self.hidden {
            return;
        }
        match e {
            PanelEvent::Search(s) => {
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
                    let all = h.modifiers().shift();
                    h.transfer_recipe_id(&c.id, all);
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
        h: &mut dyn ClientHost,
        _: &mut mod_api::ClientPlayerLoggingInEvent,
    ) {
        self.dirty.store(false, Ordering::Release);
        let b = Browser::connect(h);
        *self.client.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
    }
    fn client_player_logging_out(
        &self,
        _: &mut dyn ClientHost,
        _: &mut mod_api::ClientPlayerLoggingOutEvent,
    ) {
        *self.client.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    fn item_tooltip(&self, h: &dyn ClientHost, e: &mut mod_api::ItemTooltipEvent<'_>) {
        if !h.current_screen().is_some_and(|s| s.id == "inventory") {
            return;
        }
        let Ok(guard) = self.client.try_lock() else {
            return;
        };
        let Some(b) = guard.as_ref().filter(|v| !v.hidden) else {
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
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
        {
            b.event(h, e.event);
        }
    }
    fn input_key(&self, h: &mut dyn ClientHost, e: &mut mod_api::InputKeyEvent<'_>) {
        if e.key == "key.keyboard.o"
            && e.modifiers & 7 == 2
            && e.action == KeyAction::Press
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
        {
            b.toggle(h);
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
        if self.dirty.load(Ordering::Acquire)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
            && self.dirty.swap(false, Ordering::AcqRel)
        {
            b.reload(h);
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
