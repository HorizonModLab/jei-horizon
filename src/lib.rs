//! JEI Horizon. A local catalogue over Horizon's published recipe snapshot.
//! Only the engine handles grid transfers. No custom inventory protocol.
mod machines;
mod recipes;
mod search;
mod view;
use mod_api::{
    ClientHost, Hooks, ItemKey, ItemStack, KeyAction, PanelEvent, PanelStyle, Stack, Text,
};
use recipes::{Book, single};
use search::{Entry, Pins, Query};
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};
use view::{Hit, Paging, Panel, Sheet};
const ID: &str = "jei_horizon";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Topic {
    key: ItemKey,
    uses: bool,
    tab: usize,
    page: usize,
}
fn allowed(id: &str, menu: Option<&str>) -> bool {
    id == "inventory"
        && (matches!(
            menu,
            None | Some(
                "inventory"
                    | "minecraft:inventory"
                    | "minecraft:crafting"
                    | "minecraft:furnace"
                    | "minecraft:smoker"
                    | "minecraft:blast_furnace"
                    | "minecraft:shulker_box"
                    | "baggage_horizon:cargo"
            )
        ) || menu.is_some_and(|s| {
            s.starts_with("minecraft:generic_9x") || s.starts_with("iron_chests:")
        }))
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
    paging: Paging,
    sheet: Option<Sheet>,
    click: Option<(Hit, bool, bool)>,
    pressed: Option<i32>,
}
fn feedback(h: &mut dyn ClientHost, s: impl Into<String>) {
    let _ = h.show_action_bar(Text::literal(s.into()));
}
impl Browser {
    fn reset_sheet(&mut self) {
        self.sheet = None;
        self.click = None;
        self.escape = false;
        self.pending = None;
        self.displayed.clear();
        self.history.clear();
        self.paging.steps = 0;
        self.paging.fraction = 0.;
    }
    fn hide(&mut self, h: &mut dyn ClientHost) {
        self.reset_sheet();
        self.pressed = None;
        self.paging = Paging::default();
        if self.shown {
            h.panel_items(ID, vec![]);
            self.shown = false;
        }
    }
    fn publish(&self, h: &mut dyn ClientHost) {
        h.panel_items(
            ID,
            self.visible
                .iter()
                .skip(self.paging.first)
                .take(self.paging.capacity)
                .copied()
                .map(single)
                .collect(),
        );
    }
    fn input(&mut self, h: &mut dyn ClientHost) {
        if std::mem::take(&mut self.escape) {
            self.click = None;
            self.back(h);
            return;
        }
        if let Some(sheet) = self.sheet.as_mut() {
            sheet.ticks = sheet.ticks.wrapping_add(1);
            let steps = std::mem::take(&mut self.paging.steps);
            if let Some((hit, right, shift)) = self.click.take() {
                match hit {
                    Hit::Back => self.back(h),
                    Hit::Close => self.reset_sheet(),
                    Hit::Item(k) => self.open(h, k, right),
                    Hit::Page(by) => self.advance(h, by),
                    Hit::Category(by) => {
                        let t = self.history.last_mut().unwrap();
                        t.tab = view::turn(t.tab, by, sheet.categories);
                        t.page = 0;
                        self.draw(h);
                    }
                    Hit::Transfer => self.transfer(h, shift),
                }
            } else if steps != 0 {
                self.advance(h, steps);
            }
        } else if self.shown && !self.visible.is_empty() && self.paging.update(self.visible.len()) {
            self.publish(h);
        }
    }
    fn advance(&mut self, h: &dyn ClientHost, by: i32) {
        let Some(t) = self.history.last_mut() else {
            return;
        };
        let groups = self.book.tabs(t.key, t.uses);
        let index = groups.iter().take(t.tab).map(Vec::len).sum::<usize>() + t.page;
        let mut next = view::turn(index, by, groups.iter().map(Vec::len).sum());
        for (tab, g) in groups.iter().enumerate() {
            if next < g.len() {
                t.tab = tab;
                t.page = next;
                break;
            }
            next -= g.len();
        }
        self.draw(h);
    }
    fn transfer(&mut self, h: &mut dyn ClientHost, all: bool) {
        let Some(t) = self.history.last() else { return };
        let Some(&id) = self.displayed.get(t.page) else {
            return;
        };
        let c = &self.book.cards[id];
        if c.view.action != Some(true) {
            return;
        }
        let Some(screen) = h.current_screen() else {
            return;
        };
        if c.kind == "minecraft:crafting" && screen.menu.as_deref() != Some("minecraft:crafting") {
            if c.workbench {
                feedback(h, "Для этого рецепта нужен верстак 3×3.");
                return;
            }
            if !matches!(
                screen.menu.as_deref(),
                None | Some("inventory" | "minecraft:inventory")
            ) {
                feedback(h, "Открой инвентарь или верстак.");
                return;
            }
        }
        h.transfer_recipe_id(&c.id, all);
        self.reset_sheet();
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
        self.input(h);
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
        self.reset_sheet();
        self.paging.first = 0;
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
        self.paging.update(self.visible.len());
        self.publish(h);
    }
    fn draw(&mut self, h: &dyn ClientHost) {
        self.paging.fraction = 0.;
        self.paging.steps = 0;
        let Some(t) = self.history.last().copied() else {
            self.reset_sheet();
            return;
        };
        let groups = self.book.tabs(t.key, t.uses);
        let chosen = &groups[t.tab];
        self.displayed.clone_from(chosen);
        let index = chosen[t.page];
        let (station, icon) = recipes::category(h, &self.book.cards[index].kind, t.key);
        let name = h.hover_name(&ItemStack::of(t.key));
        let title = format!("{} · {name}", if t.uses { "Куда" } else { "Как" });
        self.sheet = Some(Sheet {
            title,
            station,
            icon: icon.item,
            recipe: self.book.show(index, t.key),
            categories: groups.len(),
            page: groups.iter().take(t.tab).map(Vec::len).sum::<usize>() + t.page,
            count: groups.iter().map(Vec::len).sum(),
            hits: vec![],
            ticks: 0,
        });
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
        let topic = Topic {
            key,
            uses,
            tab: 0,
            page: 0,
        };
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
            PanelEvent::Search(s) if self.sheet.is_none() && *s != self.query => {
                self.query.clone_from(s);
                self.catalogue(h, true);
            }
            PanelEvent::Clicked { index, right } if self.history.is_empty() => {
                if let Some(&key) = self.visible.get(self.paging.first + *index as usize) {
                    self.open(h, key, *right);
                }
            }
            PanelEvent::Key { key, stack } if self.sheet.is_none() => match key.as_str() {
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
    fn screen_render_pre(
        &self,
        h: &dyn ClientHost,
        e: &mut mod_api::ScreenRenderPreEvent<'_>,
    ) -> mod_api::Flow {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut().filter(|b| !b.hidden)
        {
            b.paging.panel = Panel::new(e.draw.size(), e.screen.rect);
            if let Some(sheet) = b.sheet.as_mut() {
                sheet.paint(h, e.draw, e.screen.mouse);
                return mod_api::Flow::Cancel;
            }
        }
        mod_api::Flow::Continue
    }
    fn screen_render_post(&self, _: &dyn ClientHost, e: &mut mod_api::ScreenRenderPostEvent<'_>) {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(guard) = self.client.try_lock()
            && let Some(b) = guard.as_ref().filter(|b| b.shown && b.sheet.is_none())
            && let Some(panel) = b.paging.panel
            && panel.capacity == b.paging.capacity
            && b.visible.len() > panel.capacity
        {
            panel.paint(
                e.draw,
                e.screen.mouse,
                b.paging.first / panel.capacity,
                b.paging.pages(b.visible.len()),
            );
        }
    }
    fn screen_mouse_scrolled_pre(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::ScreenMouseScrolledPreEvent<'_>,
    ) -> mod_api::Flow {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut().filter(|b| b.shown)
            && (b.sheet.is_some() || b.paging.panel.is_some_and(|p| p.over(e.screen.mouse)))
        {
            b.paging.wheel(e.scroll[1]);
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }
    fn screen_mouse_button_pressed_pre(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::ScreenMouseButtonPressedPreEvent<'_>,
    ) -> mod_api::Flow {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut().filter(|b| b.shown)
        {
            b.pressed = None;
            if let Some(sheet) = &b.sheet {
                if let Some(hit) = sheet.hit(e.screen.mouse)
                    && (e.button == 0 || e.button == 1 && matches!(hit, Hit::Item(_)))
                {
                    b.click = Some((hit, e.button == 1, e.modifiers & 1 != 0));
                }
            } else if let Some(panel) = b.paging.panel
                && panel.capacity == b.paging.capacity
                && b.visible.len() > panel.capacity
                && let Some(step) = panel.arrow(e.screen.mouse)
            {
                b.paging.steps = b.paging.steps.saturating_add(step);
            } else {
                return mod_api::Flow::Continue;
            }
            b.pressed = Some(e.button);
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }
    fn screen_mouse_button_released_pre(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::ScreenMouseButtonReleasedPreEvent<'_>,
    ) -> mod_api::Flow {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
            && (b.sheet.is_some() || b.pressed == Some(e.button))
        {
            b.pressed = None;
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }
    fn screen_mouse_dragged_pre(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::ScreenMouseDraggedPreEvent<'_>,
    ) -> mod_api::Flow {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(guard) = self.client.try_lock()
            && guard
                .as_ref()
                .is_some_and(|b| b.sheet.is_some() || b.pressed.is_some())
        {
            return mod_api::Flow::Cancel;
        }
        mod_api::Flow::Continue
    }
    fn screen_key_pressed_pre(
        &self,
        _: &dyn ClientHost,
        e: &mut mod_api::ScreenKeyPressedPreEvent<'_>,
    ) -> mod_api::Flow {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut().filter(|b| b.shown)
        {
            if e.key == "key.keyboard.escape" && b.pending.is_some() {
                b.pending = None;
                return mod_api::Flow::Cancel;
            }
            if let Some(sheet) = &b.sheet {
                match e.key {
                    "key.keyboard.escape" | "key.keyboard.backspace" => b.escape = true,
                    "key.keyboard.left" | "key.keyboard.page.up" => b.paging.steps -= 1,
                    "key.keyboard.right" | "key.keyboard.page.down" => b.paging.steps += 1,
                    "key.keyboard.r" | "key.keyboard.u" => {
                        if let Some(hit @ Hit::Item(_)) = sheet.hit(e.screen.mouse) {
                            b.click = Some((hit, e.key == "key.keyboard.u", false));
                        }
                    }
                    _ => (),
                }
                return mod_api::Flow::Cancel;
            }
        }
        mod_api::Flow::Continue
    }
    fn screen_closing(&self, _: &dyn ClientHost, e: &mut mod_api::ScreenClosingEvent<'_>) {
        if allowed(e.screen.id, e.screen.menu)
            && let Ok(mut guard) = self.client.try_lock()
            && let Some(b) = guard.as_mut()
        {
            b.reset_sheet();
            b.pressed = None;
            b.paging.panel = None;
        }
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
fn catalogue_uses_container_screens_but_never_creative_or_title() {
    for menu in [
        "iron_chests:quantum_chest",
        "iron_chests:iron_chest",
        "baggage_horizon:cargo",
        "minecraft:generic_9x3",
        "minecraft:generic_9x6",
        "minecraft:crafting",
        "minecraft:furnace",
        "minecraft:smoker",
        "minecraft:blast_furnace",
    ] {
        assert!(allowed("inventory", Some(menu)));
    }
    assert!(allowed("inventory", None));
    assert!(!allowed("inventory", Some("minecraft:anvil")));
    assert!(!allowed("title", None));
    assert!(!allowed("creative", None));
}
