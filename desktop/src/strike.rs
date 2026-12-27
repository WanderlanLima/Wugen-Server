//! The look of Wugen's Strike theme: a graphite ground under one leaning
//! beam, and slabs that lean with it (`Strike.kt` in the Android app).

use eframe::egui::{
    self, Align2, Color32, FontFamily, FontId, Mesh, Pos2, Rect, Response, Sense, Shape, Stroke,
    Ui, Vec2, pos2, vec2,
};

const fn rgb(n: u32) -> Color32 {
    Color32::from_rgb((n >> 16) as u8, (n >> 8) as u8, n as u8)
}

pub const CARMINE: Color32 = rgb(0xED1740);
pub const DEEP: Color32 = rgb(0xAD082B);
pub const BLUE: Color32 = rgb(0x2654FF);
pub const COAL: Color32 = rgb(0x0D0D0F);
pub const SLATE: Color32 = rgb(0x303036);
pub const PAPER: Color32 = Color32::WHITE;
pub const SOFT: Color32 = rgb(0xC9C5D0);
pub const GOOD: Color32 = rgb(0x5CE2A0);
pub const WAIT: Color32 = rgb(0xFFDB40);
pub const IDLE: Color32 = rgb(0x96919F);

pub fn color(n: u32) -> Color32 {
    rgb(n)
}

pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

pub fn setup(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, TextStyle};
    const TITLE: &[u8] = include_bytes!("../../app/src/main/res/font/montserrat_black_italic.ttf");
    const BODY: &[u8] = include_bytes!("../../app/src/main/res/font/barlow_semi_condensed.ttf");
    let mut fonts = FontDefinitions::empty();
    for (name, bytes) in [("montserrat", TITLE), ("barlow", BODY)] {
        fonts.font_data.insert(name.into(), FontData::from_static(bytes).into());
    }
    let list = |names: [&str; 2]| names.map(String::from).to_vec();
    fonts.families.insert(FontFamily::Name("title".into()), list(["montserrat", "barlow"]));
    fonts.families.insert(FontFamily::Proportional, list(["barlow", "montserrat"]));
    fonts.families.insert(FontFamily::Monospace, list(["barlow", "montserrat"]));
    ctx.set_fonts(fonts);
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|s| {
        for style in [TextStyle::Body, TextStyle::Button, TextStyle::Monospace] {
            s.text_styles.insert(style, FontId::proportional(17.0));
        }
        s.text_styles.insert(TextStyle::Small, FontId::proportional(15.0));
        s.spacing.item_spacing = vec2(10.0, 8.0);
        let v = &mut s.visuals;
        v.override_text_color = Some(PAPER);
        v.panel_fill = COAL;
        v.window_fill = rgb(0x17171A);
        v.window_stroke = Stroke::new(1.5, CARMINE);
        v.window_corner_radius = 0.into();
        v.extreme_bg_color = rgb(0x17171A);
        v.selection.bg_fill = CARMINE;
        v.selection.stroke = Stroke::new(1.5, PAPER);
        for w in [&mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active] {
            w.corner_radius = 0.into();
            w.bg_stroke = Stroke::new(1.0, rgb(0x4A4A52));
        }
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, IDLE);
    });
}

/// How far a slab of this height leans to the right.
fn lean(height: f32) -> f32 {
    (height * 0.24).min(16.0)
}

/// Corners from the top left, clockwise.
fn corners(r: Rect) -> [Pos2; 4] {
    let l = lean(r.height());
    [pos2(r.left() + l, r.top()), r.right_top(), pos2(r.right() - l, r.bottom()), r.left_bottom()]
}

/// A leaning shape shaded from its left to its right side.
fn shaded(at: [Pos2; 4], left: Color32, right: Color32) -> Shape {
    let mut m = Mesh::default();
    for (p, c) in at.into_iter().zip([left, right, right, left]) {
        m.colored_vertex(p, c);
    }
    m.add_triangle(0, 1, 2);
    m.add_triangle(0, 2, 3);
    Shape::mesh(m)
}

fn outline(ui: &Ui, r: Rect, stroke: Stroke) {
    let mut at = corners(r).to_vec();
    at.push(at[0]);
    ui.painter().add(Shape::line(at, stroke));
}

#[derive(Clone, Copy, PartialEq)]
pub enum Paint {
    Primary,
    Slate,
    Danger,
}

/// A leaning button. `size.x` 0: as wide as there is room.
pub fn slab(ui: &mut Ui, text: &str, paint: Paint, height: f32, enabled: bool) -> Response {
    let size = vec2(ui.available_width(), height);
    slab_sized(ui, text, paint, size, enabled)
}

pub fn slab_sized(ui: &mut Ui, text: &str, paint: Paint, size: Vec2, enabled: bool) -> Response {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, res) = ui.allocate_exact_size(size, sense);
    res.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, text));
    let (from, to, edge) = match paint {
        Paint::Primary => (CARMINE, DEEP, Stroke::NONE),
        Paint::Slate => (SLATE, rgb(0x1D1D21), Stroke::new(1.0, rgb(0x4A4A52))),
        Paint::Danger => (rgb(0x241014), rgb(0x1A0D10), Stroke::new(1.5, CARMINE)),
    };
    let dim = |c: Color32| if enabled { c } else { c.gamma_multiply(0.4) };
    ui.painter().add(shaded(corners(rect), dim(from), dim(to)));
    if enabled && res.hovered() {
        let glow = Color32::from_white_alpha(if res.is_pointer_button_down_on() { 56 } else { 20 });
        ui.painter().add(shaded(corners(rect), glow, glow));
    }
    if res.has_focus() {
        outline(ui, rect.shrink(1.0), Stroke::new(2.0, PAPER));
    } else if edge.width > 0.0 {
        outline(ui, rect.shrink(0.5), Stroke::new(edge.width, dim(edge.color)));
    }
    // shrinks to fit rather than run over the edges
    let room = rect.width() - 2.0 * lean(size.y) - 12.0;
    let mut font = title((size.y * 0.4).min(20.0));
    let mut line = ui.painter().layout_no_wrap(text.into(), font.clone(), dim(PAPER));
    if line.size().x > room {
        font.size *= room / line.size().x;
        line = ui.painter().layout_no_wrap(text.into(), font, dim(PAPER));
    }
    let at = Align2::CENTER_CENTER.anchor_size(rect.center(), line.size()).min;
    ui.painter().galley(at, line, PAPER);
    if enabled { res.on_hover_cursor(egui::CursorIcon::PointingHand) } else { res }
}

/// One choice of a row: carmine when it is the chosen one.
pub fn choices(ui: &mut Ui, names: &[&str], chosen: usize, enabled: bool) -> Option<usize> {
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        let n = names.len() as f32;
        let size = vec2((ui.available_width() - 2.0 * (n - 1.0)) / n, 42.0);
        for (i, name) in names.iter().enumerate() {
            let paint = if i == chosen { Paint::Primary } else { Paint::Slate };
            if slab_sized(ui, name, paint, size, enabled).clicked() {
                picked = Some(i);
            }
        }
    });
    picked
}

/// On or off, with its name beside; both can be clicked.
pub fn mark(ui: &mut Ui, on: bool, text: &str) -> bool {
    let line = ui.painter().layout_no_wrap(text.into(), title(16.0), PAPER);
    let size = vec2(42.0 + line.size().x, 30.0);
    let (rect, res) = ui.allocate_exact_size(size, Sense::click());
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, text));
    let slab = Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(30.0, 22.0));
    let fill = if on { CARMINE } else { rgb(0x17171A) };
    ui.painter().add(shaded(corners(slab), fill, fill));
    let lit = on || res.hovered() || res.has_focus();
    outline(ui, slab, Stroke::new(1.5, if lit { PAPER } else { rgb(0x8A8694) }));
    let at = pos2(rect.left() + 42.0, rect.center().y - line.size().y / 2.0);
    ui.painter().galley(at, line, PAPER);
    res.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// One of the server's colours; the chosen one has a white edge.
pub fn swatch(ui: &mut Ui, fill: Color32, chosen: bool, name: &str, size: Vec2, enabled: bool) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, res) = ui.allocate_exact_size(size, sense);
    res.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, enabled, chosen, name));
    let c = if enabled || chosen { fill } else { fill.gamma_multiply(0.4) };
    ui.painter().add(shaded(corners(rect), c, c));
    if chosen || res.has_focus() {
        outline(ui, rect.shrink(1.5), Stroke::new(3.0, PAPER));
    }
    res.on_hover_text(name).clicked()
}

/// The ground of every screen.
pub fn beam(ui: &Ui) {
    let r = ui.ctx().content_rect();
    let p = ui.painter();
    p.rect_filled(r, 0.0, COAL);
    let tall = r.height();
    let slope = tall * 0.46;
    let strip = |from: f32, wide: f32, color: Color32, strength: f32| {
        let x = r.right() - 60.0 + from;
        let at = |y: f32| x - slope * y;
        let mut m = Mesh::default();
        for (y, s) in [(0.0, strength), (0.4, strength * 0.4), (1.0, 0.0)] {
            let c = color.gamma_multiply(s);
            m.colored_vertex(pos2(at(y), r.top() + tall * y), c);
            m.colored_vertex(pos2(at(y) + wide, r.top() + tall * y), c);
        }
        for i in [0, 2] {
            m.add_triangle(i, i + 1, i + 2);
            m.add_triangle(i + 1, i + 3, i + 2);
        }
        p.add(Shape::mesh(m));
    };
    strip(-90.0, 90.0, CARMINE, 0.85);
    strip(7.0, 3.0, PAPER, 0.8);
    strip(16.0, 5.0, BLUE, 0.9);
}

/// A dark card with a leaning mark before its title.
pub fn card<R>(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(Color32::from_rgba_unmultiplied(0x17, 0x17, 0x1A, 235))
        .stroke(Stroke::new(1.0, SLATE))
        .inner_margin(16.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                for c in [CARMINE, BLUE] {
                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 18.0), Sense::hover());
                    ui.painter().add(shaded(corners(r), c, c));
                    ui.add_space(-8.0);
                }
                ui.add_space(6.0);
                ui.label(egui::RichText::new(name).font(title(19.0)));
            });
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

pub fn note(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(15.0).color(SOFT));
}

/// The window's picture: the beam's three strips.
pub fn icon(n: u32) -> egui::IconData {
    let mut rgba = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let (u, v) = ((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
            let at = u + v * 0.46;
            let c = match at {
                a if (0.36..0.72).contains(&a) => CARMINE,
                a if (0.77..0.85).contains(&a) => PAPER,
                a if (0.90..1.04).contains(&a) => BLUE,
                _ => COAL,
            };
            rgba.extend(c.to_array());
        }
    }
    egui::IconData { rgba, width: n, height: n }
}
