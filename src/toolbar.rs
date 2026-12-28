use super::{App, time};
use crate::{
    settings::MAX_AUDIO_DELAY,
    song::Song,
    view::{self, BG, GOLD, GREY, GRID, MINT, WHITE},
};
use egui::*;

pub const AIDS_MENU: &str = "practice_aids";
pub const SOUND_MENU: &str = "sound_menu";
pub const SHORTCUTS_MENU: &str = "shortcuts_menu";

pub const MINT_FILL: Color32 = Color32::from_rgb(32, 83, 81);
pub const GOLD_FILL: Color32 = Color32::from_rgb(84, 69, 43);
const MENU_FILL: Color32 = Color32::from_rgb(30, 48, 69);
const MENU_EDGE: Color32 = Color32::from_rgb(72, 97, 122);
pub const SECTION: Color32 = Color32::from_rgb(34, 53, 74);
pub const SECTION_NOW: Color32 = Color32::from_rgb(59, 83, 108);
const HEIGHT: f32 = 40.;
const SONG_ROW: f32 = 48.;
const GAP: f32 = 8.;
const SPEEDS: [usize; 10] = [40, 50, 60, 70, 75, 80, 90, 100, 110, 125];
const PERFORM_KEYS: &[(&str, &str)] = &[
    ("Tab", "Switch to Practice"),
    ("Space / PgDn", "Next page"),
    ("Shift + Space / PgUp", "Previous page"),
    ("Home", "Top of sheet"),
    ("F", "Fullscreen"),
    ("F1", "This list"),
];
const SHORTCUTS: &[(&str, &str)] = &[
    ("Tab", "Switch to Perform"),
    ("Space", "Play or pause"),
    ("Shift + Space", "Play, count-in reversed"),
    ("Ctrl + Space", "Play from the loop start"),
    ("Esc", "Close a menu, or stop"),
    ("Home", "Return to the start"),
    ("←  /  →", "Previous or next bar"),
    ("↑  /  ↓", "Faster or slower by 5%"),
    ("L", "Loop on or off"),
    ("M", "Metronome"),
    ("B", "Visual metronome"),
    ("C", "Chords only"),
    ("V", "Vocal melody"),
    ("F2", "Sound menu"),
    ("F3", "Practice aids"),
    ("F", "Fullscreen"),
    ("F1", "This list"),
];

#[derive(Clone, Copy, PartialEq)]
pub enum MapDrag {
    New(usize),
    Start,
    End,
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Start,
    Metronome,
    // The beat being counted, if a count-in is running.
    CountIn(Option<usize>),
    Loop,
    Sound,
    Eye,
    Down,
    More,
}

impl Icon {
    fn paint(self, p: &Painter, center: Pos2, ink: Color32) {
        let at = |x: f32, y: f32| center + vec2(x - 10., y - 10.) * 0.9;
        let line = |points: &[(f32, f32)], width: f32| {
            p.line(
                points.iter().map(|&(x, y)| at(x, y)).collect(),
                Stroke::new(width, ink),
            );
        };
        match self {
            Self::Play => {
                p.add(Shape::convex_polygon(
                    vec![at(6., 3.5), at(17., 10.), at(6., 16.5)],
                    ink,
                    Stroke::NONE,
                ));
            }
            Self::Pause => {
                line(&[(6.5, 3.), (6.5, 17.)], 3.5);
                line(&[(13.5, 3.), (13.5, 17.)], 3.5);
            }
            Self::Start => {
                line(&[(4., 4.), (4., 16.)], 2.);
                line(&[(16., 4.5), (16., 15.5), (7.5, 10.), (16., 4.5)], 2.);
            }
            Self::Metronome => {
                line(
                    &[(7.5, 3.), (12.5, 3.), (15.5, 17.), (4.5, 17.), (7.5, 3.)],
                    2.,
                );
                line(&[(10., 13.), (15.5, 5.)], 2.);
            }
            Self::CountIn(beat) => {
                for k in 0..4 {
                    let color = match beat {
                        Some(now) if now == k => GOLD,
                        Some(_) => ink.gamma_multiply(0.6),
                        None => ink,
                    };
                    p.text(
                        center + vec2((k % 2) as f32 * 13. - 6.5, (k / 2) as f32 * 13. - 6.5),
                        Align2::CENTER_CENTER,
                        k + 1,
                        FontId::proportional(13.),
                        color,
                    );
                }
            }
            Self::Loop => {
                line(&[(14., 2.5), (17., 5.5), (14., 8.5)], 2.);
                line(&[(17., 5.5), (5.5, 5.5), (3., 8.), (3., 10.)], 2.);
                line(&[(6., 17.5), (3., 14.5), (6., 11.5)], 2.);
                line(&[(3., 14.5), (14.5, 14.5), (17., 12.), (17., 10.)], 2.);
            }
            Self::Eye => {
                line(
                    &[
                        (0., 10.),
                        (4., 6.),
                        (7., 4.5),
                        (10., 4.),
                        (13., 4.5),
                        (16., 6.),
                        (20., 10.),
                        (16., 14.),
                        (13., 15.5),
                        (10., 16.),
                        (7., 15.5),
                        (4., 14.),
                        (0., 10.),
                    ],
                    1.7,
                );
                p.circle_filled(center, 3., ink);
            }
            Self::Sound => {
                for (x, knob) in [(4., 12.), (10., 6.5), (16., 10.)] {
                    line(&[(x, 3.), (x, 17.)], 2.);
                    line(&[(x - 2.5, knob), (x + 2.5, knob)], 2.);
                }
            }
            Self::Down => line(&[(5.5, 8.), (10., 12.5), (14.5, 8.)], 2.),
            Self::More => {
                for x in [4., 10., 16.] {
                    p.circle_filled(at(x, 10.), 1.8, ink);
                }
            }
        }
    }
}

struct Tool<'a> {
    name: &'a str,
    text: &'a str,
    icon: Option<Icon>,
    menu: bool,
    width: f32,
    fill: Color32,
    ink: Color32,
    corners: CornerRadius,
}

impl Default for Tool<'_> {
    fn default() -> Self {
        Self {
            name: "",
            text: "",
            icon: None,
            menu: false,
            width: HEIGHT,
            fill: GRID,
            ink: WHITE,
            corners: CornerRadius::same(6),
        }
    }
}

impl Tool<'_> {
    fn toggled(self, on: bool) -> Self {
        if on {
            Self {
                fill: MINT_FILL,
                ink: MINT,
                ..self
            }
        } else {
            self
        }
    }

    fn show(self, ui: &mut Ui) -> Response {
        let (r, res) = ui.allocate_exact_size(vec2(self.width, HEIGHT), Sense::click());
        res.widget_info(|| WidgetInfo::labeled(WidgetType::Button, ui.is_enabled(), self.name));
        let fill = if res.hovered() {
            self.fill.lerp_to_gamma(WHITE, 0.1)
        } else {
            self.fill
        };
        let p = ui.painter();
        p.rect_filled(r, self.corners, fill);
        if res.has_focus() {
            p.rect_stroke(r, self.corners, Stroke::new(2., WHITE), StrokeKind::Inside);
        }
        if self.text.is_empty() {
            if let Some(icon) = self.icon {
                icon.paint(p, r.center(), self.ink);
            }
            return res;
        }
        let icon_width = if self.icon.is_some() { 26. } else { 0. };
        let menu_width = if self.menu { 26. } else { 0. };
        let text = WidgetText::from(RichText::new(self.text).size(15.).color(self.ink))
            .into_galley(
                ui,
                Some(TextWrapMode::Truncate),
                self.width - 20. - icon_width - menu_width,
                FontId::proportional(15.),
            );
        let left = if self.menu {
            r.left() + 12.
        } else {
            r.center().x - (icon_width + text.size().x) / 2.
        };
        if let Some(icon) = self.icon {
            icon.paint(p, pos2(left + 9., r.center().y), self.ink);
        }
        if self.menu {
            Icon::Down.paint(p, pos2(r.right() - 18., r.center().y), self.ink);
        }
        p.galley(
            pos2(left + icon_width, r.center().y - text.size().y / 2.),
            text,
            self.ink,
        );
        res
    }
}

pub fn menu_frame() -> Frame {
    Frame::new()
        .fill(MENU_FILL)
        .stroke(Stroke::new(1., MENU_EDGE))
        .corner_radius(8)
        .inner_margin(12)
        .shadow(Shadow {
            offset: [0, 8],
            blur: 20,
            spread: 0,
            color: Color32::from_black_alpha(110),
        })
}

fn menu(
    button: &Response,
    toggle: bool,
    id: &str,
    align: RectAlign,
    width: f32,
    content: impl FnOnce(&mut Ui),
) {
    Popup::from_response(button)
        .open_memory((toggle && button.clicked()).then_some(SetOpenCommand::Toggle))
        .id(Id::new(id))
        .align(align)
        .gap(6.)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .frame(menu_frame())
        .show(|ui| {
            ui.set_width(width);
            ui.spacing_mut().interact_size.y = 32.;
            ui.spacing_mut().button_padding = vec2(10., 6.);
            content(ui);
        });
}

fn wide_button(ui: &mut Ui, text: impl Into<WidgetText>) -> bool {
    ui.add_sized([ui.available_width(), 36.], Button::new(text.into()))
        .clicked()
}

fn menu_item(ui: &mut Ui, text: &str, key: &str, enabled: bool) -> bool {
    ui.add_enabled(
        enabled,
        Button::new((text, Atom::grow(), RichText::new(key).color(GREY)))
            .frame_when_inactive(false)
            .min_size(vec2(ui.available_width(), 36.)),
    )
    .clicked()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Stepper {
    Speed,
    TextSize,
    Zoom,
    AudioDelay,
    Capo,
    Transpose,
    Bar { looping: bool },
}

impl Stepper {
    pub fn show<N: emath::Numeric + Ord + Send + Sync + Default>(
        self,
        ui: &mut Ui,
        value: &mut N,
        range: std::ops::RangeInclusive<N>,
    ) -> Response {
        let (min, max) = (*range.start(), *range.end());
        let (width, height, side, step) = match self {
            Self::Speed => (126., HEIGHT, 34., 5),
            Self::TextSize => (126., HEIGHT, 34., 10),
            Self::Zoom => (116., 32., 29., 20),
            Self::AudioDelay => (116., 32., 29., 5),
            _ => (116., 32., 29., 1),
        };
        let size = vec2(width, height);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.;
            ui.spacing_mut().button_padding.x = 3.;
            let button = |text, left| {
                let radius = if left {
                    CornerRadius {
                        nw: 6,
                        sw: 6,
                        ..CornerRadius::ZERO
                    }
                } else {
                    CornerRadius {
                        ne: 6,
                        se: 6,
                        ..CornerRadius::ZERO
                    }
                };
                Button::new(RichText::new(text).size(16.).color(WHITE))
                    .corner_radius(radius)
                    .min_size(vec2(side, height))
            };
            if ui.add(button("−", true)).clicked() {
                *value = N::from_f64(value.to_f64() - f64::from(step)).max(min);
            }
            let res = ui
                .scope(|ui| {
                    ui.spacing_mut().interact_size = vec2(width - side * 2., height);
                    ui.style_mut().visuals.widgets.inactive.corner_radius = CornerRadius::ZERO;
                    ui.style_mut().visuals.widgets.hovered.corner_radius = CornerRadius::ZERO;
                    ui.style_mut().visuals.widgets.active.corner_radius = CornerRadius::ZERO;
                    // Keep the preview local until release when a change would restart playback.
                    let id = ui.next_auto_id().with("preview");
                    let mut preview = ui
                        .data_mut(|data| data.remove_temp::<N>(id))
                        .unwrap_or(*value);
                    let mut input = DragValue::new(&mut preview)
                        .range(range)
                        .update_while_editing(false);
                    if matches!(self, Self::Speed | Self::Zoom | Self::TextSize) {
                        input = input
                            .custom_formatter(|v, _| format!("{v:.0}%"))
                            .custom_parser(|text| text.trim_end_matches('%').parse().ok());
                    }
                    if self == Self::AudioDelay {
                        input = input
                            .custom_formatter(|v, _| format!("{v:.0} ms"))
                            .custom_parser(|text| text.trim_end_matches("ms").trim().parse().ok());
                    }
                    if self == Self::Speed {
                        ui.style_mut().explanation_tooltips = false;
                    }
                    let res = ui.add(input);
                    let defer = matches!(
                        self,
                        Self::Speed | Self::Transpose | Self::Bar { looping: true }
                    );
                    if defer && res.dragged() {
                        ui.data_mut(|data| data.insert_temp(id, preview));
                    } else if res.changed() || res.drag_stopped() {
                        *value = preview;
                    }
                    if self == Self::Speed && res.clicked() {
                        res.surrender_focus();
                    }
                    res
                })
                .inner;
            if ui.add(button("+", false)).clicked() {
                *value = N::from_f64(value.to_f64() + f64::from(step)).min(max);
            }
            res
        })
        .inner
    }
}

pub fn toggle_fullscreen(ctx: &Context) {
    ctx.send_viewport_cmd(ViewportCommand::Fullscreen(
        !ctx.input(|i| i.viewport().fullscreen.unwrap_or(false)),
    ));
}

pub fn section_bars(s: &Song, i: usize) -> (usize, usize) {
    (
        s.sections[i].0,
        s.sections.get(i + 1).map_or(s.bars(), |next| next.0 - 1),
    )
}

impl App {
    // Returns the chosen song so the caller can switch after the frame is drawn.
    pub fn toolbar(&mut self, ui: &mut Ui, menu_open: bool) -> usize {
        let s = self.songs[self.index].clone();
        let bar = (s.beat(self.clock.t).max(0.) as usize / s.beats_per_bar + 1).min(s.bars());
        if !ui.ctx().egui_wants_keyboard_input() {
            self.handle_shortcuts(ui, &s, bar);
        }
        let mut selected = self.index;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let wide = ui.available_width() >= 1126.;
            let sound_width = if wide { 208. } else { 120. };
            let clock_width = if wide { 156. } else { 40. };
            let fixed = 104. + 126. + 179. + sound_width + clock_width + 5. * HEIGHT + 10. * GAP;
            let spare = (ui.available_width() - fixed).max(80.);
            let song_width = spare.min(240.);

            self.play_tools(ui);
            self.song_picker(ui, song_width, &mut selected);
            ui.add_space(spare - song_width);
            self.position(ui, &s, bar, clock_width, wide);
            self.speed_tools(ui);
            self.timing_tools(ui, &s);
            self.loop_tools(ui, &s);
            let sound = Tool {
                name: "Sound",
                text: if wide {
                    self.mix.source_name(!s.instrumentals.is_empty())
                } else {
                    "Sound"
                },
                icon: Some(Icon::Sound),
                menu: true,
                width: sound_width,
                ..Default::default()
            }
            .show(ui)
            .on_hover_text("Sound (F2)");
            menu(
                &sound,
                true,
                SOUND_MENU,
                RectAlign::BOTTOM_END,
                360.,
                |ui| self.mix.show(ui, !s.instrumentals.is_empty()),
            );
            let aids = Tool {
                name: "Practice aids",
                icon: Some(Icon::Eye),
                ..Default::default()
            }
            .toggled(self.aids != view::PracticeAids::default())
            .show(ui)
            .on_hover_text("Practice aids (F3)");
            menu(&aids, true, AIDS_MENU, RectAlign::BOTTOM_END, 280., |ui| {
                ui.label(RichText::new("Practice aids").size(16.).color(WHITE));
                ui.checkbox(
                    &mut self.aids.hide_vocal_cues,
                    "Hide vocal melody and timed lyrics",
                );
                ui.checkbox(&mut self.aids.hide_lyrics, "Hide all lyrics");
                ui.separator();
                ui.checkbox(&mut self.aids.hide_next_chord, "Hide next chord");
                ui.checkbox(&mut self.aids.hide_chords, "Hide all chords");
                ui.separator();
                ui.checkbox(&mut self.aids.visual_metronome, "Visual metronome")
                    .on_hover_text("Show the beat without changing the audio (B)");
            });
            self.more_tools(ui);
        });
        ui.add_space(3.);
        self.song_map(ui, &s, menu_open);
        selected
    }

    fn song_picker(&self, ui: &mut Ui, song_width: f32, selected: &mut usize) {
        let song = Tool {
            name: "Song",
            text: &self.songs[self.index].title,
            menu: true,
            width: song_width,
            ..Default::default()
        }
        .show(ui);
        menu(
            &song,
            true,
            "song_menu",
            RectAlign::BOTTOM_START,
            300.,
            |ui| {
                const VISIBLE_ROWS: usize = 10;
                ui.spacing_mut().item_spacing.y = 2.;
                let stride = SONG_ROW + ui.spacing().item_spacing.y;
                let visible = self.songs.len().min(VISIBLE_ROWS);
                ui.set_height(stride * visible as f32 - ui.spacing().item_spacing.y);
                let mut list = ScrollArea::vertical();
                if song.clicked() {
                    let first = self
                        .index
                        .saturating_sub(VISIBLE_ROWS / 2)
                        .min(self.songs.len().saturating_sub(VISIBLE_ROWS));
                    list = list.vertical_scroll_offset(first as f32 * stride);
                }
                list.show_rows(ui, SONG_ROW, self.songs.len(), |ui, rows| {
                    self.song_rows(ui, rows, selected)
                });
            },
        );
    }

    pub fn perform_toolbar(&mut self, ui: &mut Ui) -> usize {
        let mut selected = self.index;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            let spare = ui.available_width() - (126. + 170. + 106. + HEIGHT + 5. * GAP);
            let width = spare.min(350.);
            self.song_picker(ui, width, &mut selected);
            ui.allocate_ui_with_layout(
                vec2(spare - width, HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new(self.sheet.page_label()).color(GREY))
                    });
                },
            );
            Stepper::TextSize
                .show(ui, &mut self.sheet.size, 60..=180)
                .on_hover_text("Sheet text size");
            let labels = ["Auto columns", "1 column", "2 columns", "3 columns"];
            let columns = Tool {
                name: "Columns",
                text: labels[self.sheet.columns],
                menu: true,
                width: 170.,
                ..Default::default()
            }
            .show(ui);
            menu(
                &columns,
                true,
                "columns_menu",
                RectAlign::BOTTOM_END,
                155.,
                |ui| {
                    for (i, label) in labels.iter().enumerate() {
                        if wide_button(ui, *label) {
                            self.sheet.columns = i;
                            ui.close();
                        }
                    }
                },
            );
            if (Tool {
                name: "Diagrams",
                text: "Diagrams",
                width: 106.,
                ..Default::default()
            })
            .toggled(self.sheet.diagrams)
            .show(ui)
            .clicked()
            {
                self.sheet.diagrams = !self.sheet.diagrams;
            }
            self.more_tools(ui);
        });
        ui.add_space(6.);
        selected
    }

    fn play_tools(&mut self, ui: &mut Ui) {
        let play = Tool {
            name: "Play or pause",
            text: if self.playing { "Pause" } else { "Play" },
            icon: Some(if self.playing {
                Icon::Pause
            } else {
                Icon::Play
            }),
            width: 104.,
            fill: MINT,
            ink: BG,
            ..Default::default()
        }
        .show(ui)
        .on_hover_text(if self.repeat {
            "Space to play or pause\nCtrl+Space or Ctrl+click to play from the loop start"
        } else {
            "Space to play or pause"
        });
        if play.clicked() {
            self.play_pause(ui.input(|i| i.modifiers.ctrl));
        }
        let start = Tool {
            name: "Return to the start",
            icon: Some(Icon::Start),
            ..Default::default()
        }
        .show(ui)
        .on_hover_text("Return to the start (Home)");
        if start.clicked() {
            self.seek(0.);
        }
    }

    fn song_rows(&self, ui: &mut Ui, rows: std::ops::Range<usize>, selected: &mut usize) {
        for i in rows {
            let song = &self.songs[i];
            let (r, res) =
                ui.allocate_exact_size(vec2(ui.available_width(), SONG_ROW), Sense::click());
            res.widget_info(|| WidgetInfo::labeled(WidgetType::Button, true, &song.title));
            let current = i == self.index;
            if current || res.hovered() || res.has_focus() {
                ui.painter()
                    .rect_filled(r, 6., if current { MINT_FILL } else { GRID });
            }
            let ink = if current { MINT } else { WHITE };
            for (text, size, color, y) in
                [(&song.title, 15., ink, 15.), (&song.artist, 13., GREY, 34.)]
            {
                let text = WidgetText::from(RichText::new(text).size(size).color(color))
                    .into_galley(
                        ui,
                        Some(TextWrapMode::Truncate),
                        r.width() - 74.,
                        FontId::proportional(size),
                    );
                ui.painter().galley(
                    pos2(r.left() + 12., r.top() + y - text.size().y / 2.),
                    text,
                    color,
                );
            }
            ui.painter().text(
                r.right_center() - vec2(12., 0.),
                Align2::RIGHT_CENTER,
                time(song.duration),
                FontId::proportional(14.),
                GREY,
            );
            if res.clicked() {
                *selected = i;
                ui.close();
            }
        }
    }

    fn speed_tools(&mut self, ui: &mut Ui) {
        let old = self.speed;
        let speed = Stepper::Speed
            .show(ui, &mut self.speed, 40..=125)
            .on_hover_text("Drag to adjust speed or click for presets");
        menu(&speed, true, "speed_menu", RectAlign::BOTTOM, 304., |ui| {
            Grid::new("speeds").spacing([6., 6.]).show(ui, |ui| {
                for (i, percent) in SPEEDS.into_iter().enumerate() {
                    let (fill, ink) = if percent == self.speed {
                        (MINT_FILL, MINT)
                    } else {
                        (GRID, WHITE)
                    };
                    let text = RichText::new(format!("{percent}%")).color(ink);
                    if ui
                        .add_sized([56., 36.], Button::new(text).fill(fill))
                        .clicked()
                    {
                        self.speed = percent;
                        ui.close();
                    }
                    if i % 5 == 4 {
                        ui.end_row();
                    }
                }
            });
        });
        if old != self.speed {
            self.restart_if_playing();
        }
    }

    fn timing_tools(&mut self, ui: &mut Ui, s: &Song) {
        let metronome = Tool {
            name: "Metronome",
            icon: Some(Icon::Metronome),
            ..Default::default()
        }
        .toggled(self.mix.metronome.enabled)
        .show(ui)
        .on_hover_text("Metronome (M)");
        if metronome.clicked() {
            self.mix.metronome.enabled = !self.mix.metronome.enabled;
        }
        let beat = (self.clock.remaining > 0.)
            .then(|| view::count_beat(s, self.clock))
            .filter(|&beat| beat >= 0.)
            .map(|beat| beat as usize);
        let count = Tool {
            name: "Count-in",
            icon: Some(Icon::CountIn(beat)),
            ..Default::default()
        }
        .toggled(self.mix.count.enabled)
        .show(ui)
        .on_hover_text("Count-in");
        if count.clicked() {
            self.mix.count.enabled = !self.mix.count.enabled;
        }
    }

    fn loop_tools(&mut self, ui: &mut Ui, s: &Song) {
        let (fill, ink) = if self.repeat {
            (GOLD_FILL, GOLD)
        } else {
            (GRID, WHITE)
        };
        let edit = ui
            .scope(|ui| {
                ui.spacing_mut().item_spacing.x = 1.;
                let toggle = Tool {
                    name: "Loop",
                    text: &format!("Loop {}–{}", self.a, self.b),
                    icon: Some(Icon::Loop),
                    width: 146.,
                    fill,
                    ink,
                    corners: CornerRadius {
                        nw: 6,
                        sw: 6,
                        ..CornerRadius::ZERO
                    },
                    ..Default::default()
                }
                .show(ui)
                .on_hover_text("Loop on or off (L)");
                if toggle.clicked() {
                    self.toggle_loop();
                }
                Tool {
                    name: "Edit loop bars",
                    icon: Some(Icon::Down),
                    width: 32.,
                    fill,
                    ink,
                    corners: CornerRadius {
                        ne: 6,
                        se: 6,
                        ..CornerRadius::ZERO
                    },
                    ..Default::default()
                }
                .show(ui)
                .on_hover_text("Edit loop bars")
            })
            .inner;
        menu(
            &edit,
            true,
            "loop_menu",
            RectAlign::BOTTOM_END,
            316.,
            |ui| {
                let old = (self.a, self.b);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Bars").color(GREY));
                    Stepper::Bar {
                        looping: self.repeat,
                    }
                    .show(ui, &mut self.a, 1..=self.b);
                    ui.label(RichText::new("to").color(GREY));
                    Stepper::Bar {
                        looping: self.repeat,
                    }
                    .show(ui, &mut self.b, self.a..=s.bars());
                });
                if old != (self.a, self.b) && self.repeat {
                    self.start_loop();
                }
                ui.add_space(4.);
                let section = s.section(self.clock.t);
                if wide_button(ui, format!("Loop {}", s.sections[section].1)) {
                    (self.a, self.b) = section_bars(s, section);
                    self.start_loop();
                    ui.close();
                }
            },
        );
    }

    fn key_tools(&mut self, ui: &mut Ui) {
        let song = &self.songs[self.index];
        let guitar = &mut self.guitars[self.index];
        let mut semitones = guitar.semitones;
        let mut capo = guitar.capo;
        let id = ui.make_persistent_id("key_picker");
        let mut choosing = ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
        ui.horizontal(|ui| {
            ui.add_space(10.);
            ui.label(format!("Original   {}", song.key));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let key = ui.add_sized(
                    [116., 32.],
                    Button::new((format!("Key   {}", guitar.sounding_key), Atom::grow())),
                );
                Icon::Down.paint(ui.painter(), key.rect.right_center() - vec2(18., 0.), WHITE);
                if key.clicked() {
                    choosing = !choosing;
                }
            });
        });
        if choosing {
            Grid::new("target_keys").spacing([4., 4.]).show(ui, |ui| {
                for (i, (name, shift)) in crate::guitar::key_choices(&song.key)
                    .into_iter()
                    .enumerate()
                {
                    let active = name == guitar.sounding_key;
                    let (fill, ink) = if active {
                        (MINT_FILL, MINT)
                    } else {
                        (GRID, WHITE)
                    };
                    if ui
                        .add_sized(
                            [61., 30.],
                            Button::new(RichText::new(name).color(ink)).fill(fill),
                        )
                        .clicked()
                    {
                        semitones = shift;
                        choosing = false;
                    }
                    if i % 4 == 3 {
                        ui.end_row();
                    }
                }
            });
        }
        ui.data_mut(|d| d.insert_temp(id, choosing));
        ui.horizontal(|ui| {
            ui.add_space(10.);
            ui.label("Transpose");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                Stepper::Transpose
                    .show(ui, &mut semitones, -12..=12)
                    .on_hover_text("Semitones from the original recording");
            });
        });
        ui.horizontal(|ui| {
            ui.add_space(10.);
            ui.label("Capo");
            ui.label(RichText::new(format!("{} shapes", guitar.shape_key)).color(MINT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                Stepper::Capo.show(ui, &mut capo, 0..=crate::guitar::MAX_CAPO);
            });
        });
        if menu_item(
            ui,
            "Reset capo",
            &format!("Chart · {}", song.capo),
            capo != song.capo,
        ) {
            capo = song.capo;
        }
        if menu_item(
            ui,
            "Reset to chart",
            &song.key,
            semitones != 0 || capo != song.capo,
        ) {
            capo = song.capo;
            semitones = 0;
        }
        let pitch_changed = semitones != guitar.semitones;
        if pitch_changed || capo != guitar.capo {
            *guitar = crate::guitar::Guitar::new(song, capo, semitones);
        }
        if pitch_changed {
            self.restart_if_playing();
        }
    }

    fn more_tools(&mut self, ui: &mut Ui) {
        let more = Tool {
            name: "More",
            icon: Some(Icon::More),
            ..Default::default()
        }
        .show(ui)
        .on_hover_text("More");
        let mut shortcuts = false;
        menu(
            &more,
            true,
            "more_menu",
            RectAlign::BOTTOM_END,
            256.,
            |ui| {
                ui.label(RichText::new("View").color(GREY));
                ui.horizontal(|ui| {
                    for (performing, name) in [(false, "Practice"), (true, "Perform")] {
                        let active = self.performing == performing;
                        let (fill, ink) = if active {
                            (MINT_FILL, MINT)
                        } else {
                            (GRID, WHITE)
                        };
                        if ui
                            .add_sized(
                                [124., 36.],
                                Button::new(RichText::new(name).color(ink)).fill(fill),
                            )
                            .clicked()
                            && !active
                        {
                            self.switch_view(ui.ctx());
                            ui.close();
                        }
                    }
                });
                ui.separator();
                if !self.performing {
                    ui.horizontal(|ui| {
                        ui.add_space(10.);
                        ui.label(RichText::new("Zoom").color(WHITE));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut zoom = (self.zoom * 100.).round() as usize;
                            Stepper::Zoom.show(ui, &mut zoom, 80..=200);
                            self.zoom = zoom as f32 / 100.;
                        });
                    });
                    ui.horizontal(|ui| {
                        ui.add_space(10.);
                        ui.label(RichText::new("Audio delay").color(WHITE))
                            .on_hover_text(
                                "Raise this if the metronome clicks after the beat flashes",
                            );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let delay = &mut self.settings.current.audio_delay;
                            Stepper::AudioDelay.show(ui, delay, 0..=MAX_AUDIO_DELAY);
                            self.audio.set_delay(*delay);
                        });
                    });
                    if menu_item(ui, "Calibrate audio delay", "", true) {
                        self.start_calibration();
                        ui.close();
                    }
                }
                ui.separator();
                self.key_tools(ui);
                ui.separator();
                if cfg!(not(feature = "sdl-host")) && menu_item(ui, "Fullscreen", "F", true) {
                    toggle_fullscreen(ui.ctx());
                    ui.close();
                }
                if menu_item(ui, "Keyboard shortcuts", "F1", true) {
                    shortcuts = true;
                }
                if self.performing || cfg!(feature = "sdl-host") {
                    return;
                }
                ui.separator();
                if menu_item(ui, "Export MP4", "", self.export.is_none()) {
                    if let Err(e) = self.start_export() {
                        self.message = e.to_string();
                    }
                    ui.ctx().request_repaint();
                    ui.close();
                }
            },
        );
        if shortcuts {
            Popup::open_id(ui.ctx(), Id::new(SHORTCUTS_MENU));
        }
        menu(
            &more,
            false,
            SHORTCUTS_MENU,
            RectAlign::BOTTOM_END,
            330.,
            |ui| {
                ui.label(RichText::new("Keyboard shortcuts").size(16.).color(WHITE));
                ui.add_space(4.);
                Grid::new("shortcut_list")
                    .spacing([16., 6.])
                    .show(ui, |ui| {
                        for &(keys, action) in if self.performing {
                            PERFORM_KEYS
                        } else {
                            SHORTCUTS
                        } {
                            Frame::new()
                                .fill(BG)
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(8, 3))
                                .show(ui, |ui| ui.label(RichText::new(keys).color(MINT)));
                            ui.label(RichText::new(action).color(WHITE));
                            ui.end_row();
                        }
                    });
            },
        );
    }

    fn position(&self, ui: &mut Ui, s: &Song, bar: usize, width: f32, full: bool) {
        let (r, res) = ui.allocate_exact_size(vec2(width, HEIGHT), Sense::hover());
        let font = FontId::proportional(15.);
        let now = time(self.clock.t);
        let total = time(s.duration);
        if !full {
            ui.painter()
                .text(r.center(), Align2::CENTER_CENTER, &now, font, WHITE);
            res.on_hover_text(format!("Bar {bar}, {now} / {total}"));
            return;
        }
        let clock = ui.painter().text(
            r.right_center() - vec2(6., 0.),
            Align2::RIGHT_CENTER,
            format!("{now} / {total}"),
            font.clone(),
            WHITE,
        );
        ui.painter().text(
            clock.left_center() - vec2(14., 0.),
            Align2::RIGHT_CENTER,
            format!("Bar {bar}"),
            font,
            GOLD,
        );
    }

    fn song_map(&mut self, ui: &mut Ui, s: &Song, menu_open: bool) {
        let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.), Sense::hover());
        let map = Rect::from_min_size(row.min, vec2(row.width(), 30.));
        let strip = Rect::from_min_size(map.left_bottom(), vec2(map.width(), 20.));
        self.section_lane(ui, s, map, menu_open);

        let res = ui.interact(strip, ui.id().with("progress"), Sense::click_and_drag());
        let head = strip.left() + strip.width() * (self.clock.t / s.duration) as f32;
        let y = strip.center().y;
        let track = Rect::from_x_y_ranges(strip.x_range(), y - 2.0..=y + 2.0);
        ui.painter().rect_filled(track, 2., GRID);
        ui.painter().rect_filled(track.with_max_x(head), 2., MINT);
        ui.painter().circle_filled(pos2(head, y), 6., WHITE);
        self.scrub(&res, false);
    }

    fn section_lane(&mut self, ui: &mut Ui, s: &Song, r: Rect, menu_open: bool) {
        let res = ui.interact(r, ui.id().with("sections"), Sense::click_and_drag());
        let x = |t: f64| r.left() + r.width() * (t / s.duration) as f32;
        let right = |bar| x(s.bar(bar)) - if bar < s.bars() { 2. } else { 0. };
        let bar_at = |pos: Pos2| {
            let t = f64::from((pos.x - r.left()) / r.width()) * s.duration;
            (s.beat(t).max(0.) as usize / s.beats_per_bar + 1).min(s.bars())
        };
        let section_at = |pos| s.sections.partition_point(|e| e.0 <= bar_at(pos)) - 1;
        let edge_at = |app: &Self, pos: Pos2| {
            let start = (x(s.bar(app.a - 1)) - pos.x).abs();
            let end = (x(s.bar(app.b)) - pos.x).abs();
            if !app.repeat || start.min(end) >= 7. {
                None
            } else if start < end {
                Some(MapDrag::Start)
            } else {
                Some(MapDrag::End)
            }
        };
        if res.drag_started_by(PointerButton::Primary)
            && let Some(pos) = ui.input(|i| i.pointer.press_origin())
        {
            self.map_drag = Some(edge_at(self, pos).unwrap_or(MapDrag::New(bar_at(pos))));
        }
        if let (Some(drag), Some(pos)) = (self.map_drag, res.interact_pointer_pos()) {
            let bar = bar_at(pos);
            match drag {
                MapDrag::New(first) => (self.a, self.b) = (first.min(bar), first.max(bar)),
                MapDrag::Start => self.a = bar.min(self.b),
                MapDrag::End => self.b = bar.max(self.a),
            }
        }
        if res.drag_stopped() && self.map_drag.take().is_some() {
            self.start_loop();
        }
        // A click outside an open menu only closes it.
        if res.clicked()
            && !menu_open
            && let Some(pos) = res.interact_pointer_pos()
        {
            self.seek(s.bar(s.sections[section_at(pos)].0 - 1));
        }
        // egui opens context menus on release, and only if the pointer barely moved.
        // Open on press instead, and keep the matching release from closing the menu.
        let (pressed, released) = ui.input(|i| {
            (
                i.pointer.button_pressed(PointerButton::Secondary),
                i.pointer.button_released(PointerButton::Secondary),
            )
        });
        let open = (pressed || res.long_touched()).then(|| {
            SetOpenCommand::Bool(!menu_open && (res.contains_pointer() || res.long_touched()))
        });
        let menu = Popup::context_menu(&res)
            .open_memory(open)
            .close_behavior(if released {
                PopupCloseBehavior::IgnoreClicks
            } else {
                PopupCloseBehavior::CloseOnClick
            })
            .frame(menu_frame().inner_margin(5));
        let menu_id = menu.get_id();
        menu.show(|ui| {
            // The menu stays with the section it was opened on while the pointer moves.
            let Some(pos) = Popup::position_of_id(ui.ctx(), menu_id) else {
                return;
            };
            let section = section_at(pos);
            ui.set_width(170.);
            if menu_item(ui, &format!("Loop {}", s.sections[section].1), "", true) {
                (self.a, self.b) = section_bars(s, section);
                self.start_loop();
            }
        });

        let p = ui.painter();
        let current = s.section(self.clock.t);
        for (i, (_, name)) in s.sections.iter().enumerate() {
            let (first, last) = section_bars(s, i);
            let block = Rect::from_x_y_ranges(x(s.bar(first - 1))..=right(last), r.y_range());
            let (fill, ink) = if i == current {
                (SECTION_NOW, WHITE)
            } else {
                (SECTION, GREY)
            };
            p.rect_filled(block, 4., fill);
            if block.width() >= 40. {
                let name = WidgetText::from(RichText::new(name).size(13.).color(ink)).into_galley(
                    ui,
                    Some(TextWrapMode::Truncate),
                    block.width() - 10.,
                    FontId::proportional(13.),
                );
                p.galley(
                    pos2(block.left() + 5., block.center().y - name.size().y / 2.),
                    name,
                    ink,
                );
            }
        }
        let hovered = res.hover_pos().and_then(|pos| edge_at(self, pos));
        let active = self.map_drag.or(hovered);
        if self.repeat || self.map_drag.is_some() {
            let range = Rect::from_x_y_ranges(
                x(s.bar(self.a - 1))..=x(s.bar(self.b)),
                r.top()..=r.bottom() + 4.,
            );
            p.rect_filled(range, 3., GOLD.gamma_multiply(0.18));
            p.rect_filled(range.with_min_y(range.bottom() - 5.), 2., GOLD);
            // Leave a gap between the grips even when one bar is only a few pixels wide.
            let width = range.width().max(12.).min(r.width());
            let left =
                (range.center().x - width / 2.).clamp(r.left(), (r.right() - width).max(r.left()));
            for (edge, x) in [(MapDrag::Start, left), (MapDrag::End, left + width - 5.)] {
                p.rect_filled(
                    Rect::from_min_size(pos2(x, range.bottom() - 14.), vec2(5., 14.)),
                    2.,
                    if active == Some(edge) { WHITE } else { GOLD },
                );
            }
        }
        if let Some(pos) = res.hover_pos() {
            let on_edge = matches!(active, Some(MapDrag::Start | MapDrag::End));
            let (first, last) = section_bars(s, section_at(pos));
            let name = &s.sections[section_at(pos)].1;
            res.on_hover_cursor(if on_edge {
                CursorIcon::ResizeHorizontal
            } else {
                CursorIcon::PointingHand
            })
            .on_hover_text_at_pointer(if on_edge {
                "Drag to adjust the loop".to_owned()
            } else {
                format!("{name}, bars {first}–{last}\nDrag to loop bars, right-click to loop the section")
            });
        }
    }

    pub fn notices(&mut self, ctx: &Context) {
        if self.export.is_none() && self.message.is_empty() && self.error.is_empty() {
            return;
        }
        Area::new(Id::new("notices"))
            .anchor(Align2::LEFT_BOTTOM, vec2(12., -12.))
            .show(ctx, |ui| {
                if let Some(job) = &self.export {
                    menu_frame().show(ui, |ui| {
                        let percent = job.percent();
                        let status = if percent == 100 {
                            "Finalizing"
                        } else {
                            "Exporting"
                        };
                        ui.set_width(320.);
                        ui.horizontal(|ui| {
                            let name = format!("{status} {}", super::export_name(&job.output));
                            ui.add_sized(
                                [268., 20.],
                                Label::new(RichText::new(&name).color(WHITE)).truncate(),
                            )
                            .on_hover_text(name);
                            if percent < 100 {
                                ui.colored_label(MINT, format!("{percent}%"));
                            }
                        });
                        ui.add(
                            ProgressBar::new(f32::from(percent) / 100.)
                                .fill(MINT)
                                .desired_height(6.),
                        );
                    });
                }
                for (text, color) in [(&mut self.message, MINT), (&mut self.error, GOLD)] {
                    if text.is_empty() {
                        continue;
                    }
                    menu_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.colored_label(color, text.as_str());
                            if ui.button("Dismiss").clicked() {
                                text.clear();
                            }
                        });
                    });
                }
            });
    }
}
