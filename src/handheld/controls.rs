// Large buttons, labels and rows for the touchscreen. Positions are in pixels.
use crate::{
    toolbar::MINT_FILL,
    view::{BG, GRID, MINT, PANEL, WHITE},
};
use egui::*;

const GAP: f32 = 12.;
const RADIUS: f32 = 14.;

// Splits a length into parts. A size of 0 takes an equal share of what is left.
fn split<const N: usize>(length: f32, gap: f32, sizes: [f32; N]) -> [(f32, f32); N] {
    let fixed: f32 = sizes.iter().sum::<f32>() + gap * (N - 1) as f32;
    let open = sizes.iter().filter(|&&size| size == 0.).count().max(1);
    let share = (length - fixed) / open as f32;
    let mut at = 0.;
    sizes.map(|size| {
        let size = if size == 0. { share } else { size };
        let start = at;
        at += size + gap;
        (start, size)
    })
}

pub fn rows<const N: usize>(r: Rect, sizes: [f32; N]) -> [Rect; N] {
    split(r.height(), GAP, sizes)
        .map(|(y, h)| Rect::from_min_size(r.min + vec2(0., y), vec2(r.width(), h)))
}

pub fn columns<const N: usize>(r: Rect, sizes: [f32; N]) -> [Rect; N] {
    columns_with_gap(r, GAP, sizes)
}

pub fn columns_with_gap<const N: usize>(r: Rect, gap: f32, sizes: [f32; N]) -> [Rect; N] {
    split(r.width(), gap, sizes)
        .map(|(x, w)| Rect::from_min_size(r.min + vec2(x, 0.), vec2(w, r.height())))
}

pub fn on_fill(on: bool) -> Color32 {
    if on { MINT_FILL } else { GRID }
}

pub fn on_ink(on: bool) -> Color32 {
    if on { MINT } else { WHITE }
}

pub fn button(ui: &mut Ui, r: Rect, id: impl AsIdSalt, fill: Color32) -> Response {
    segment(ui, r, id, fill, CornerRadius::same(RADIUS as u8))
}

fn segment(
    ui: &mut Ui,
    r: Rect,
    id: impl AsIdSalt,
    fill: Color32,
    corners: CornerRadius,
) -> Response {
    let res = ui.interact(r, ui.id().with(id), Sense::click());
    let fill = if res.is_pointer_button_down_on() {
        fill.lerp_to_gamma(if fill == MINT { BG } else { WHITE }, 0.2)
    } else {
        fill
    };
    ui.painter().rect_filled(r, corners, fill);
    res
}

pub struct Stepper {
    pub less: Response,
    pub more: Response,
    // For the caller to draw the value in.
    pub value: Rect,
}

// Minus and plus joined to the value between them.
pub fn stepper(ui: &mut Ui, r: Rect, side: f32) -> Stepper {
    let radius = RADIUS as u8;
    let left = CornerRadius {
        nw: radius,
        sw: radius,
        ..CornerRadius::ZERO
    };
    let right = CornerRadius {
        ne: radius,
        se: radius,
        ..CornerRadius::ZERO
    };
    let [minus, value, plus] = columns_with_gap(r, 2., [side, 0., side]);
    let less = segment(ui, minus, "less", GRID, left);
    let more = segment(ui, plus, "more", GRID, right);
    let p = ui.painter();
    Icon::Minus.paint(p, minus.center(), 18., WHITE);
    Icon::Plus.paint(p, plus.center(), 18., WHITE);
    p.rect_filled(value, 0., PANEL);
    Stepper { less, more, value }
}

pub fn outline(p: &Painter, r: Rect) {
    p.rect_stroke(r, RADIUS, Stroke::new(4., WHITE), StrokeKind::Inside);
}

pub fn label(p: &Painter, at: Pos2, align: Align2, text: &str, size: f32, ink: Color32) -> Rect {
    p.text(at, align, text, FontId::proportional(size), ink)
}

// A label that shrinks to `room`, and is cut off if it would become too small.
pub fn fit(
    p: &Painter,
    at: Pos2,
    align: Align2,
    text: &str,
    size: f32,
    ink: Color32,
    room: f32,
) -> Rect {
    let width = p
        .layout_no_wrap(text.to_owned(), FontId::proportional(size), ink)
        .size()
        .x;
    let shrunk = (size * room / width).clamp((size * 0.7).min(20.), size);
    let mut job =
        text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(shrunk), ink);
    job.wrap = text::TextWrapping::truncate_at_width(room + 1.);
    let galley = p.layout_job(job);
    let r = align.anchor_size(at, galley.size());
    p.galley(r.min, galley, ink);
    r
}

pub fn two_lines(p: &Painter, r: Rect, small: &str, large: &str, ink: Color32) {
    let at = |y| r.left_center() + vec2(0., y);
    let left = Align2::LEFT_CENTER;
    let muted = ink.gamma_multiply(0.7);
    label(p, at(-17.), left, small, 22., muted);
    fit(p, at(13.), left, large, 28., ink, r.width() - 10.);
}

// A row of small triangles. The font has no arrows of the right size.
pub fn arrows(p: &Painter, center: Pos2, names: &str, size: f32, ink: Color32) {
    let count = names.chars().count() as f32;
    for (i, name) in names.chars().enumerate() {
        let x = (i as f32 + 0.5 - count / 2.) * size * 2.3;
        let turn = match name {
            '▲' => -90_f32,
            '▼' => 90.,
            '◀' => 180.,
            _ => 0.,
        };
        let rot = emath::Rot2::from_angle(turn.to_radians());
        let points = [(-0.6, -0.9), (0.8, 0.), (-0.6, 0.9)]
            .map(|(x, y)| rot * (vec2(x, y) * size))
            .map(|v| center + vec2(x, 0.) + v);
        p.add(Shape::convex_polygon(points.to_vec(), ink, Stroke::NONE));
    }
}

fn is_arrow(name: &str) -> bool {
    name.starts_with(['▲', '▼', '◀', '▶'])
}

pub fn glyph_width(p: &Painter, name: &str) -> f32 {
    let text = if is_arrow(name) {
        name.chars().count() as f32 * 18.
    } else {
        p.layout_no_wrap(name.to_owned(), FontId::proportional(19.), WHITE)
            .size()
            .x
    };
    (text + 18.).max(36.)
}

// The name of a button on the handheld, in a pill.
pub fn glyph(p: &Painter, center: Pos2, name: &str, ink: Color32) {
    let r = Rect::from_center_size(center, vec2(glyph_width(p, name), 36.));
    p.rect_stroke(r, 18., Stroke::new(2., ink), StrokeKind::Inside);
    if is_arrow(name) {
        arrows(p, center, name, 8., ink);
    } else {
        label(p, center, Align2::CENTER_CENTER, name, 19., ink);
    }
}

pub fn label_with_glyph(p: &Painter, r: Rect, text: &str, name: &str, ink: Color32) {
    let font = FontId::proportional(28.);
    let galley = p.layout_no_wrap(text.to_owned(), font, ink);
    let pill = glyph_width(p, name);
    let left = r.center().x - (galley.size().x + 10. + pill) / 2.;
    let x = left + galley.size().x + 10. + pill / 2.;
    let y = r.center().y;
    p.galley(pos2(left, y - galley.size().y / 2.), galley, ink);
    glyph(p, pos2(x, y), name, ink.gamma_multiply(0.7));
}

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Previous,
    Next,
    Left,
    Right,
    Minus,
    Plus,
}

impl Icon {
    // `size` is half the icon's height.
    pub fn paint(self, p: &Painter, center: Pos2, size: f32, ink: Color32) {
        let at = |x: f32, y: f32| center + vec2(x, y) * size;
        let line = Stroke::new((size * 0.24).max(4.), ink);
        let fill = |points: [Pos2; 3]| {
            p.add(Shape::convex_polygon(points.to_vec(), ink, Stroke::NONE));
        };
        let bar = |x: f32, width: f32| {
            let r = Rect::from_center_size(at(x, 0.), vec2(width, 2.) * size);
            p.rect_filled(r, size * 0.1, ink);
        };
        match self {
            Self::Play => fill([at(-0.7, -1.), at(0.95, 0.), at(-0.7, 1.)]),
            Self::Pause => {
                bar(-0.45, 0.5);
                bar(0.45, 0.5);
            }
            Self::Previous => {
                fill([at(0.8, -1.), at(0.8, 1.), at(-0.5, 0.)]);
                bar(-0.8, 0.22);
            }
            Self::Next => {
                fill([at(-0.8, -1.), at(0.5, 0.), at(-0.8, 1.)]);
                bar(0.8, 0.22);
            }
            Self::Left | Self::Right => {
                let side = if matches!(self, Self::Left) { 1. } else { -1. };
                let points = [(0.35, -0.8), (-0.4, 0.), (0.35, 0.8)];
                p.add(Shape::line(
                    points.map(|(x, y)| at(x * side, y)).to_vec(),
                    line,
                ));
            }
            Self::Minus | Self::Plus => {
                p.line_segment([at(-1., 0.), at(1., 0.)], line);
                if matches!(self, Self::Plus) {
                    p.line_segment([at(0., -1.), at(0., 1.)], line);
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Slide {
    // Pressed, and not moved far enough to tell a slide from a scroll.
    Pressed(Pos2),
    Sliding { from: f32, percent: u8 },
}

// Returns the new percentage while a finger slides sideways from `r`. A finger that moves
// up or down first scrolls the list instead.
pub fn slide(ui: &mut Ui, r: Rect, percent: u8) -> Option<u8> {
    const START: f32 = 10.;
    const STEP: f32 = 15.;
    let id = ui.id().with("slide");
    let res = ui.interact(r, id, Sense::click());
    let (pressed, down, pos) = ui.input(|i| {
        let p = &i.pointer;
        (p.primary_pressed(), p.primary_down(), p.interact_pos())
    });
    let pos = pos?;
    let mut state = ui.data(|d| d.get_temp::<Slide>(id));
    if pressed && res.is_pointer_button_down_on() {
        state = Some(Slide::Pressed(pos));
    }
    if let Some(Slide::Pressed(origin)) = state
        && down
    {
        let moved = pos - origin;
        if moved.abs().max_elem() >= START {
            state = (moved.x.abs() > moved.y.abs()).then(|| {
                // Takes the drag from the list.
                ui.ctx().set_dragged_id(id);
                let from = origin.x + START * moved.x.signum();
                Slide::Sliding { from, percent }
            });
        }
    }
    let mut new = None;
    if let Some(Slide::Sliding { from, percent }) = state {
        let steps = ((pos.x - from) / STEP).round() as i32;
        new = Some((i32::from(percent) + 5 * steps).clamp(0, 100) as u8);
    }
    ui.data_mut(|d| match state {
        Some(state) if down => {
            d.insert_temp(id, state);
        }
        _ => d.remove::<Slide>(id),
    });
    new
}

// A list to scroll by dragging. Rows come from `next_row`.
pub fn scroll_rows(ui: &mut Ui, r: Rect, id: &str, add: impl FnOnce(&mut Ui)) {
    ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(id), |ui| {
        ui.spacing_mut().item_spacing.y = GAP;
        ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink(false)
            .scroll_source(scroll_area::ScrollSource::ALL)
            .scroll_bar_visibility(scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, add);
    });
}

pub fn next_row(ui: &mut Ui, height: f32, reveal: bool) -> Rect {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    if reveal {
        ui.scroll_to_rect(r, None);
    }
    r
}
