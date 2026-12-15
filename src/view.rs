//! The native panel keeps the edit box, item tooltips and inventory hit testing.
//! Recipes replace only the drawing and input of the open screen. No menu is
//! opened or closed, so its server window, cursor and crafting grid survive.
use super::*;
use mod_api::{DrawContext, RecipeLayout, RecipeView};

pub type Rect = [f32; 4];
fn inside([x, y, w, h]: Rect, [mx, my]: [f32; 2]) -> bool {
    (x..x + w).contains(&mx) && (y..y + h).contains(&my)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Panel {
    bar: Rect,
    area: Rect,
    pub capacity: usize,
}

impl Panel {
    // Stable Classic uses 18px cells, a 2px margin, a 20px header and a
    // bottom search field. Leave the entire container to its own handlers.
    pub fn new([w, h]: [f32; 2], [x, _, width, _]: Rect) -> Option<Self> {
        let left = x + width + 2.;
        let columns = ((w - left - 2.) / 18.).floor().min(12.) as usize;
        let rows = ((h - 48.) / 18.).floor() as usize;
        if columns < 2 || rows == 0 {
            return None;
        }
        let width = (columns as f32 * 18.).max(80.);
        let start = w - width - 2.;
        Some(Self {
            bar: [start, 2., width, 20.],
            area: [left, 0., w - left, h],
            capacity: columns * rows,
        })
    }
    pub fn over(self, mouse: [f32; 2]) -> bool {
        inside(self.area, mouse)
    }
    fn buttons(self) -> [Rect; 2] {
        let [x, y, w, h] = self.bar;
        [[x, y, 20., h], [x + w - 20., y, 20., h]]
    }
    pub fn arrow(self, mouse: [f32; 2]) -> Option<i32> {
        self.buttons()
            .iter()
            .position(|&r| inside(r, mouse))
            .map(|i| if i == 0 { -1 } else { 1 })
    }
    pub fn paint(self, d: &mut dyn DrawContext, mouse: [f32; 2], page: usize, pages: usize) {
        let [x, y, w, h] = self.bar;
        d.fill([x + 20., y, w - 40., h], 0xff25222c);
        for (r, label) in self.buttons().into_iter().zip(["<", ">"]) {
            let _ = d.widget_button(r, &Text::literal(label), true, inside(r, mouse));
        }
        let count = format!("{}/{pages}", page + 1);
        let width = d.text_width(&count);
        if width <= w - 40. {
            centre(d, &count, x + w / 2., y + 6., 0xffffffff);
        } else {
            centre(d, &(page + 1).to_string(), x + w / 2., y + 1., 0xffffffff);
            centre(d, &pages.to_string(), x + w / 2., y + 11., 0xffb5c5d0);
        }
    }
}

#[derive(Default)]
pub struct Paging {
    pub panel: Option<Panel>,
    pub first: usize,
    pub capacity: usize,
    pub steps: i32,
    pub fraction: f64,
}
impl Paging {
    pub fn wheel(&mut self, dy: f64) {
        if dy.is_finite() {
            self.fraction -= dy.clamp(-32., 32.);
            self.steps = self.steps.saturating_add(self.fraction.trunc() as i32);
            self.fraction = self.fraction.fract();
        }
    }
    pub fn pages(&self, len: usize) -> usize {
        len.div_ceil(self.capacity.max(1)).max(1)
    }
    pub fn update(&mut self, len: usize) -> bool {
        let cap = self.panel.map_or(8192, |p| p.capacity);
        let old = (self.first, self.capacity);
        self.capacity = cap;
        let pages = self.pages(len);
        let page = (self.first / cap).min(pages - 1);
        self.first = turn(page, std::mem::take(&mut self.steps), pages) * cap;
        old != (self.first, cap)
    }
}
pub fn turn(index: usize, delta: i32, count: usize) -> usize {
    (index as i64 + i64::from(delta)).rem_euclid(count as i64) as usize
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Hit {
    Item(ItemKey),
    Back,
    Close,
    Page(i32),
    Category(i32),
    Transfer,
}

pub struct Sheet {
    pub title: String,
    pub station: String,
    pub icon: ItemKey,
    pub recipe: RecipeView,
    pub categories: usize,
    pub page: usize,
    pub count: usize,
    pub hits: Vec<(Rect, Hit)>,
    pub ticks: usize,
}
fn centre(d: &mut dyn DrawContext, s: &str, x: f32, y: f32, color: u32) {
    d.text(s, [(x - d.text_width(s) / 2.).floor(), y], color, false);
}
fn fit(d: &dyn DrawContext, s: &str, limit: f32) -> String {
    if d.text_width(s) <= limit {
        return s.into();
    }
    let mut out = String::new();
    for c in s.chars().take(64) {
        out.push(c);
        if d.text_width(&out) > limit - 10. {
            out.pop();
            break;
        }
    }
    out.push_str("...");
    out
}
fn bevel(d: &mut dyn DrawContext, [x, y, w, h]: Rect, light: u32, face: u32, dark: u32) {
    d.fill([x, y, w, h], dark);
    d.fill([x, y, w - 1., h - 1.], light);
    d.fill([x + 1., y + 1., w - 2., h - 2.], face);
}
impl Sheet {
    pub fn hit(&self, mouse: [f32; 2]) -> Option<Hit> {
        self.hits
            .iter()
            .find(|(r, _)| inside(*r, mouse))
            .map(|(_, a)| *a)
    }
    pub fn paint(&mut self, h: &dyn ClientHost, d: &mut dyn DrawContext, mouse: [f32; 2]) {
        let (page, count) = (self.page, self.count);
        let [w, height] = d.size();
        let x = ((w - 212.) / 2.).floor();
        let y = ((height - 164.) / 2.).floor();
        let (cx, cy) = (x + 106., y + 81.);
        d.fill([0., 0., w, height], 0xb012101a);
        d.fill([x - 1., y - 1., 214., 166.], 0xff101014);
        bevel(d, [x, y, 212., 164.], 0xffffffff, 0xffc6c6c6, 0xff555555);
        self.hits.clear();
        let mut button = |d: &mut dyn DrawContext, r: Rect, label: &str, hit: Hit| {
            let _ = d.widget_button(r, &Text::literal(label), true, inside(r, mouse));
            self.hits.push((r, hit));
        };
        button(d, [x + 5., y + 5., 20., 18.], "<", Hit::Back);
        button(d, [x + 187., y + 5., 20., 18.], "x", Hit::Close);
        let title = fit(d, &self.title, 156.);
        centre(d, &title, cx, y + 10., 0xff292632);
        if self.categories > 1 {
            button(d, [x + 8., y + 27., 16., 16.], "<", Hit::Category(-1));
            button(d, [x + 188., y + 27., 16., 16.], ">", Hit::Category(1));
        }
        let station = fit(d, &self.station, 132.);
        let sx = (cx - d.text_width(&station) / 2.).floor();
        d.item(self.icon, [sx - 17., y + 27.], 16.);
        d.text(&station, [sx + 3., y + 31.], 0xff424250, false);
        bevel(
            d,
            [x + 7., y + 46., 198., 88.],
            0xff777777,
            0xffb0b0b0,
            0xffeeeeee,
        );
        if count > 1 {
            button(d, [x + 8., y + 139., 20., 18.], "<", Hit::Page(-1));
            button(d, [x + 184., y + 139., 20., 18.], ">", Hit::Page(1));
        }
        centre(
            d,
            &format!("{} / {}", page + 1, count),
            cx,
            y + 144.,
            0xff35313b,
        );
        let v = &self.recipe;
        if v.action == Some(true) {
            button(d, [x + 181., y + 104., 18., 18.], "+", Hit::Transfer);
        }
        let mut slot = |d: &mut dyn DrawContext, sx: f32, sy: f32, entries: &[Stack]| {
            let rect = [sx, sy, 18., 18.];
            bevel(d, rect, 0xff373737, 0xff888888, 0xffffffff);
            if !entries.is_empty() {
                let s = &entries[(self.ticks / 20) % entries.len()];
                if let Some(item) = ItemStack::new(s.item, s.count.max(1)) {
                    d.gui_draw_item_with(&item, [sx + 1., sy + 1.], None);
                    self.hits.push((rect, Hit::Item(s.item)));
                }
            }
            if inside(rect, mouse) {
                d.fill(rect, 0x55ffffff);
            }
        };
        let grid = matches!(v.layout, RecipeLayout::Grid);
        let cols = if grid {
            v.width.clamp(1, 3) as usize
        } else {
            v.slots.len().clamp(1, 3)
        };
        let rows = v.slots.len().div_ceil(cols);
        for (i, values) in v.slots.iter().enumerate() {
            slot(
                d,
                x + 46. - 9. * cols as f32 + 18. * (i % cols) as f32,
                cy - 9. * rows as f32 + 18. * (i / cols) as f32,
                values,
            );
        }
        // The arrow is geometry so it survives resource packs without Unicode arrows.
        d.fill([x + 81., cy - 2., 19., 4.], 0xfffbfbfb);
        for n in 0..7 {
            let i = n as f32;
            d.fill([x + 98. + i, cy - 7. + i, 1., 14. - 2. * i], 0xfffbfbfb);
        }
        let results = v.results.len();
        for (i, result) in v.results.iter().enumerate() {
            slot(
                d,
                x + 144. - 9. * results as f32 + 18. * i as f32,
                cy - 9.,
                &result.stacks,
            );
        }
        let note = fit(d, &v.note, 164.);
        centre(d, &note, x + 96., y + 117., 0xff33313a);
        let tip = match self.hit(mouse) {
            Some(Hit::Item(k)) => Some(h.hover_name(&ItemStack::of(k))),
            Some(Hit::Back) => Some("Назад (Esc)".to_owned()),
            Some(Hit::Close) => Some("Вернуться в меню".to_owned()),
            Some(Hit::Transfer) => Some("В сетку  •  Shift — максимум".to_owned()),
            _ => None,
        };
        if let Some(s) = tip {
            let _ = d.gui_tooltip(&[Text::literal(s)], mouse);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wheel_wraps_resizes_and_ignores_inventory() {
        let panel = Panel::new([400., 260.], [112., 47., 176., 166.]).unwrap();
        assert_eq!(panel.capacity, 66);
        assert!(panel.over([340., 102.]));
        assert!(!panel.over([274., 102.]));
        assert_eq!(panel.arrow([390., 10.]), Some(1));
        let mut p = Paging {
            panel: Some(panel),
            ..Paging::default()
        };
        p.update(133);
        p.wheel(-0.25);
        assert!(!p.update(133));
        p.wheel(-0.75);
        assert!(p.update(133));
        assert_eq!(p.first, 66);
        p.wheel(-2.);
        p.update(133);
        assert_eq!(p.first, 0);
        p.wheel(1.);
        p.update(133);
        assert_eq!(p.first, 132);
        p.panel = Panel::new([270., 200.], [47., 17., 176., 166.]);
        p.update(133);
        assert_eq!(p.first, 128);
        p.update(2);
        assert_eq!(p.first, 0);
    }
}
