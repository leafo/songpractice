// The layout for a handheld with two 1024x768 screens. The top one shows the music and
// the bottom one is a touchscreen with the controls. Every control also has a button.
mod battery;
mod controls;
mod listen;
mod options;
mod spread;
mod tuner;

use crate::{
    App,
    library::Window,
    mixer::Mixer,
    time, toolbar,
    view::{self, BG, GOLD, GREY, GRID, MINT, WHITE},
};
use battery::Battery;
use controls::*;
use egui::*;
use listen::Listener;
use options::{Change, Tab};
use spread::Spread;
use std::time::{Duration, Instant};
use tuner::Tuner;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Press {
    A,
    B,
    X,
    Y,
    Up,
    Down,
    Left,
    Right,
    StickUp,
    StickDown,
    StickLeft,
    StickRight,
    L1,
    R1,
    L2,
    R2,
    Start,
    Select,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Player,
    Songs,
    Options(Tab),
    Sheet,
    Tuner,
}

// What the bottom screen shows that can change without any input.
#[derive(PartialEq)]
struct Shown {
    playing: bool,
    section: usize,
    progress: u32,
    error: String,
    string: Option<usize>,
}

pub struct Handheld {
    pub window: Window,
    page: Page,
    // The selected row of a list, and the key within the grid of keys.
    row: usize,
    key: usize,
    // Scroll to the selected row in the next frame.
    reveal: bool,
    // The person chose the loop's bars. Otherwise the loop is the current section.
    loop_chosen: bool,
    sheet: Option<Spread>,
    sheet_page: usize,
    zoom: usize,
    keys: Vec<Key>,
    mix: Mixer,
    shown: Option<Shown>,
    // Asking whether to quit.
    asking: bool,
    pub quit: bool,
    battery: Battery,
    // Listens while its page is open.
    tuner: Option<Tuner>,
    // The last input or sound.
    active: Instant,
    // The screens are off.
    resting: bool,
}

// A picture that stays for long leaves a mark on the screens.
const REST: Duration = Duration::from_secs(2 * 60);
// The chord sheet is also for playing without the recording.
const SHEET_REST: Duration = Duration::from_secs(10 * 60);

fn current_bar(app: &App) -> usize {
    let s = &app.songs[app.index];
    (s.beat(app.clock.t).max(0.) as usize / s.beats_per_bar + 1).min(s.bars())
}

impl Handheld {
    pub fn new(window: Window) -> Self {
        Self {
            window,
            page: Page::Player,
            row: 0,
            key: 0,
            reveal: false,
            loop_chosen: false,
            sheet: None,
            sheet_page: 0,
            zoom: 0,
            keys: vec![],
            mix: Mixer::default(),
            shown: None,
            asking: false,
            quit: false,
            battery: Battery::find("/sys/class/power_supply".as_ref()),
            tuner: None,
            active: Instant::now(),
            resting: false,
        }
    }

    // Moves the clock and passes on changed settings. `work` is the time the top screen's
    // last frame took, in seconds.
    pub fn update(&mut self, ctx: &Context, work: Option<f32>, touching: bool) {
        let Some(app) = self.window.app() else {
            return;
        };
        app.advance_clock(ctx, work);
        if let Some(tuner) = &mut self.tuner {
            tuner.update();
        }
        if app.mix != self.mix {
            self.mix = app.mix;
            app.audio.set_levels(app.levels());
        }
        if !app.playing {
            app.finish_timing();
        }
        // Wait for the end of a touch instead of writing the file in every frame.
        if !touching && let Err(e) = app.settings.save_changes() {
            app.error = format!("{e:#}");
        }
    }

    pub fn playing(&mut self) -> bool {
        self.window.app().is_some_and(|app| app.playing)
    }

    // The time until the screens go off, if nothing happens.
    pub fn rest_in(&mut self, input: bool, now: Instant) -> Duration {
        let sounding = self.tuner.as_ref().is_some_and(Tuner::hears);
        if input || sounding || self.playing() {
            self.active = now;
        }
        let limit = if self.page == Page::Sheet {
            SHEET_REST
        } else {
            REST
        };
        limit.saturating_sub(now - self.active)
    }

    pub fn resting(&self) -> bool {
        self.resting
    }

    pub fn rest(&mut self) {
        self.resting = true;
        // Closes the microphone.
        self.tuner = None;
    }

    pub fn wake(&mut self, now: Instant) {
        self.resting = false;
        self.active = now;
        if self.page == Page::Tuner {
            self.open(Page::Tuner);
        }
    }

    // Whether the bottom screen is out of date, apart from input.
    pub fn bottom_changed(&mut self) -> bool {
        let Some(app) = self.window.app() else {
            return false;
        };
        let s = &app.songs[app.index];
        let shown = Shown {
            playing: app.playing,
            section: s.section(app.clock.t),
            progress: (app.clock.t / s.duration * 250.) as u32,
            error: app.error.clone(),
            string: self.tuner.as_ref().and_then(Tuner::string),
        };
        let changed = self.shown.as_ref() != Some(&shown);
        self.shown = Some(shown);
        changed
    }

    pub fn press(&mut self, press: Press, ctx: &Context) {
        if self.asking {
            match press {
                Press::A => self.quit = true,
                Press::B | Press::Start => self.asking = false,
                _ => {}
            }
            return;
        }
        if press == Press::Start {
            self.asking = true;
            return;
        }
        let Some(app) = self.window.app() else {
            if press == Press::A {
                self.window.check_again(ctx);
            }
            return;
        };
        if app.calibration.is_some() {
            match press {
                Press::A => self.keys.extend([Key::Space, Key::Enter]),
                Press::B => self.keys.push(Key::Escape),
                _ => {}
            }
            return;
        }
        if press == Press::B && !app.error.is_empty() {
            app.error.clear();
            return;
        }
        match self.page {
            Page::Player => self.press_player(press),
            Page::Sheet => self.press_sheet(press),
            Page::Tuner => self.press_tuner(press),
            Page::Songs | Page::Options(_) => self.press_list(press),
        }
    }

    fn open(&mut self, page: Page) {
        self.page = page;
        self.row = match (page, self.window.app()) {
            (Page::Songs, Some(app)) => app.index,
            _ => 0,
        };
        self.key = 0;
        self.reveal = true;
        self.tuner = None;
        if page == Page::Tuner {
            if let Some(app) = self.window.app() {
                app.pause();
            }
            // Tests don't use the microphone.
            let listener = (!cfg!(test)).then(Listener::start);
            self.tuner = Some(Tuner::new(listener));
        }
    }

    fn press_tuner(&mut self, press: Press) {
        let Some(tuner) = &mut self.tuner else {
            return;
        };
        match press {
            Press::Left | Press::StickLeft => tuner.choose_beside(false),
            Press::Right | Press::StickRight => tuner.choose_beside(true),
            Press::A => tuner.play(),
            Press::X => tuner.chosen = None,
            Press::B => self.open(Page::Player),
            Press::Y => self.open(Page::Options(Tab::Sound)),
            Press::Select => self.open(Page::Sheet),
            _ => {}
        }
    }

    fn press_player(&mut self, press: Press) {
        let Some(app) = self.window.app() else {
            return;
        };
        let s = app.songs[app.index].clone();
        let bar = current_bar(app);
        match press {
            Press::A => app.play_pause(false),
            Press::Left => app.seek(s.bar(bar.saturating_sub(2))),
            Press::Right => app.seek(s.bar(bar)),
            Press::Up | Press::Down => {
                let old = app.speed;
                app.speed = if press == Press::Up {
                    (old + 5).min(125)
                } else {
                    (old - 5).max(40)
                };
                if app.speed != old {
                    app.restart_if_playing();
                }
            }
            Press::L1 | Press::R1 => skip_section(app, press == Press::R1),
            Press::L2 => {
                app.a = bar;
                if app.b < bar {
                    app.b = toolbar::section_bars(&s, s.section(app.clock.t)).1.max(bar);
                }
                self.loop_chosen = true;
                if app.repeat {
                    app.restart_if_playing();
                }
            }
            Press::R2 => {
                app.b = bar;
                if app.a > bar || !self.loop_chosen {
                    app.a = toolbar::section_bars(&s, s.section(app.clock.t)).0.min(bar);
                }
                self.loop_chosen = true;
                app.repeat = true;
                app.restart_if_playing();
            }
            Press::X => {
                if !app.repeat {
                    (app.a, app.b) = loop_bars(app, self.loop_chosen);
                }
                app.toggle_loop();
            }
            Press::B => self.open(Page::Songs),
            Press::Y => self.open(Page::Options(Tab::Sound)),
            Press::Select => self.open(Page::Sheet),
            _ => {}
        }
    }

    fn press_sheet(&mut self, press: Press) {
        let (pages, can_grow) = self
            .sheet
            .as_ref()
            .map_or((1, true), |s| (s.pages, s.can_grow));
        match press {
            Press::Up | Press::StickUp if can_grow => self.zoom += 1,
            Press::Down | Press::StickDown => self.zoom = self.zoom.saturating_sub(1),
            Press::Left | Press::StickLeft => {
                self.sheet_page = self.sheet_page.saturating_sub(1);
            }
            Press::Right | Press::StickRight => {
                self.sheet_page = (self.sheet_page + 1).min(pages - 1);
            }
            Press::Select => self.open(Page::Player),
            Press::Y => self.open(Page::Options(Tab::Sound)),
            Press::A | Press::L1 | Press::R1 => {
                if let Some(app) = self.window.app() {
                    match press {
                        Press::A => app.play_pause(false),
                        _ => skip_section(app, press == Press::R1),
                    }
                }
            }
            _ => {}
        }
    }

    fn press_list(&mut self, press: Press) {
        let Some(app) = self.window.app() else {
            return;
        };
        let rows = match self.page {
            Page::Options(tab) => options::rows(app, tab).len(),
            _ => app.songs.len(),
        };
        self.reveal = true;
        let on_keys = self.page == Page::Options(Tab::Key) && self.row == 0;
        match press {
            Press::Up | Press::StickUp if on_keys && self.key >= 4 => self.key -= 4,
            Press::Down | Press::StickDown if on_keys && self.key < 8 => self.key += 4,
            Press::Left | Press::StickLeft if on_keys => self.key = self.key.saturating_sub(1),
            Press::Right | Press::StickRight if on_keys => self.key = (self.key + 1).min(11),
            Press::A if on_keys => self.change(0, Change::Pick(self.key)),
            Press::Up | Press::StickUp => self.row = self.row.saturating_sub(1),
            Press::Down | Press::StickDown => self.row = (self.row + 1).min(rows - 1),
            Press::Left | Press::StickLeft => self.change(self.row, Change::Less),
            Press::Right | Press::StickRight => self.change(self.row, Change::More),
            Press::A => self.change(self.row, Change::Press),
            Press::B => self.open(Page::Player),
            Press::Select => self.open(Page::Sheet),
            Press::X if self.page != Page::Songs => self.open(Page::Tuner),
            Press::Y if self.page == Page::Songs => self.open(Page::Options(Tab::Sound)),
            Press::Y => self.open(Page::Player),
            Press::L1 | Press::R1 => {
                if let Page::Options(tab) = self.page {
                    self.open(Page::Options(tab.beside(press == Press::R1)));
                }
            }
            _ => {}
        }
    }

    // Changes a row of the open list, by touch or with a button.
    fn change(&mut self, row: usize, change: Change) {
        self.row = row;
        let Some(app) = self.window.app() else {
            return;
        };
        match self.page {
            Page::Options(tab) => options::change(app, tab, row, change),
            Page::Songs if change == Change::Press => {
                if row != app.index {
                    app.select_song(row);
                    self.loop_chosen = false;
                    self.sheet_page = 0;
                    self.zoom = 0;
                }
                self.open(Page::Player);
            }
            _ => {}
        }
    }

    fn update_sheet(&mut self, p: &Painter) {
        let Some(app) = self.window.app() else {
            return;
        };
        let guitar = &app.guitars[app.index];
        let key = spread::Key {
            song: app.index,
            capo: guitar.capo,
            semitones: guitar.semitones,
            zoom: self.zoom,
        };
        if self.sheet.as_ref().is_none_or(|sheet| sheet.key != key) {
            let sheet = Spread::new(p, key, &app.songs[app.index], guitar);
            // Stay at the same place in the song when its number of pages changes.
            if let Some(old) = self.sheet.as_ref().filter(|old| old.key.song == key.song) {
                self.sheet_page = self.sheet_page * sheet.pages / old.pages;
            }
            self.sheet_page = self.sheet_page.min(sheet.pages - 1);
            self.sheet = Some(sheet);
        }
    }

    pub fn top(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        p.rect_filled(ui.max_rect(), 0., BG);
        if self.page == Page::Sheet {
            self.update_sheet(&p);
        }
        let Some(app) = self.window.app() else {
            return;
        };
        if app.calibration.is_some() {
            let text = "Calibrating audio delay";
            let center = ui.max_rect().center();
            label(&p, center, Align2::CENTER_CENTER, text, 34., GREY);
        } else if let (Page::Sheet, Some(sheet)) = (self.page, &self.sheet) {
            sheet.draw(&p, 2 * self.sheet_page);
        } else if let Some(tuner) = &self.tuner {
            tuner.draw(ui);
            draw_battery(&p, self.battery.reading());
        } else {
            let battery = self.battery.reading();
            draw_music(&p, app, battery);
            if battery.is_some() {
                ui.ctx().request_repaint_after(battery::REFRESH);
            }
            if app.playing {
                ui.ctx().request_repaint();
            }
        }
        if let Some(timing) = &mut app.timing {
            timing.end_ui();
        }
    }

    pub fn bottom(&mut self, ui: &mut Ui) {
        self.bottom_page(ui);
        if self.asking
            && let Some(quit) = quit_dialog(ui)
        {
            self.quit = quit;
            self.asking = false;
            ui.ctx().request_repaint();
        }
    }

    fn bottom_page(&mut self, ui: &mut Ui) {
        let calibrating = self.window.app().map(|app| app.calibration.is_some());
        // These pages come from the desktop, where everything is smaller.
        let scale = if calibrating == Some(false) { 1. } else { 1.3 };
        if ui.ctx().zoom_factor() != scale {
            // The new size applies from the next frame.
            ui.ctx().set_zoom_factor(scale);
            ui.ctx().request_repaint();
            ui.painter().rect_filled(ui.max_rect(), 0., BG);
            return;
        }
        let Some(app) = self.window.app() else {
            return self.window.show(ui, None);
        };
        if let Some(calibration) = app.calibration.take() {
            let events = self.keys.drain(..).map(|key| Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            let events: Vec<_> = events.collect();
            ui.input_mut(|i| {
                i.events.extend(events);
            });
            app.calibrate(ui, calibration);
            if app.playing {
                ui.ctx().request_repaint();
            }
            return;
        }
        ui.painter().rect_filled(ui.max_rect(), 0., BG);
        if self.page == Page::Sheet {
            return self.sheet_bottom(ui);
        }
        let area = ui.max_rect().shrink(16.);
        let mut pressed = None;
        let mut changed = None;
        let mut opened = None;
        match self.page {
            Page::Player => (pressed, opened) = player(ui, area, app, self.loop_chosen),
            Page::Songs => {
                let [header, list] = rows(area, [96., 0.]);
                pressed = list_header(ui, header, "Songs", &[("▲▼", "Move"), ("A", "Open")]);
                let chosen = songs(ui, list, app, self.row, self.reveal);
                changed = chosen.map(|row| (row, Change::Press));
            }
            Page::Options(tab) => {
                let [header, body] = rows(area, [96., 0.]);
                let hints = [("L1", ""), ("R1", "Page"), ("▲▼", "Move"), ("◀▶", "Change")];
                pressed = list_header(ui, header, "Options", &hints);
                let [side, body] = columns(body, [220., 0.]);
                let [a, b, c, d, tuner, quit] = rows(side, [0.; 6]);
                opened = options::tabs(ui, [a, b, c, d], tab).map(Page::Options);
                if button(ui, tuner, "tuner", GRID).clicked() {
                    pressed = Some(Press::X);
                }
                label_with_glyph(ui.painter(), tuner, "Tuner", "X", WHITE);
                if button(ui, quit, "quit", GRID).clicked() {
                    pressed = Some(Press::Start);
                }
                label_with_glyph(ui.painter(), quit, "Quit", "Start", WHITE);
                let selected = (self.row, self.key);
                changed = options::show(ui, body, app, tab, selected, self.reveal);
            }
            Page::Tuner => {
                let [header, strings, actions] = rows(area, [96., 0., 120.]);
                pressed = list_header(ui, header, "Tuner", &[("◀▶", "String")]);
                if let Some(tuner) = &mut self.tuner {
                    if let Some(string) = tuner.strings(ui, strings) {
                        tuner.chosen = Some(string);
                        pressed = Some(Press::A);
                    }
                    let [auto, note] = columns(actions, [0., 0.]);
                    let on = tuner.chosen.is_none();
                    if button(ui, auto, "auto", on_fill(on)).clicked() {
                        pressed = Some(Press::X);
                    }
                    label_with_glyph(ui.painter(), auto, "Auto", "X", on_ink(on));
                    if button(ui, note, "note", tuner.note_fill()).clicked() {
                        pressed = Some(Press::A);
                    }
                    label_with_glyph(ui.painter(), note, "Play note", "A", tuner.note_ink());
                }
            }
            Page::Sheet => {}
        }
        if std::mem::take(&mut self.reveal) {
            // egui can drag a new list from its second frame on.
            ui.ctx().request_repaint();
        }
        if error_strip(ui, &app.error) {
            app.error.clear();
        } else if let Some(press) = pressed {
            self.press(press, ui.ctx());
        } else if let Some(page) = opened {
            self.open(page);
        } else if let Some((row, change)) = changed {
            if let Change::Pick(key) = change {
                self.key = key;
            }
            self.change(row, change);
        } else {
            return;
        }
        // Show the result of the touch.
        ui.ctx().request_repaint();
    }

    fn sheet_bottom(&mut self, ui: &mut Ui) {
        let p = ui.painter().clone();
        self.update_sheet(&p);
        if let Some(sheet) = &self.sheet {
            sheet.draw(&p, 2 * self.sheet_page + 1);
            if sheet.pages > 1 {
                let text = format!("Page {} of {}", self.sheet_page + 1, sheet.pages);
                let corner = ui.max_rect().right_bottom() - vec2(16., 12.);
                let galley = p.layout_no_wrap(text, FontId::proportional(22.), GREY);
                let r = Align2::RIGHT_BOTTOM.anchor_size(corner, galley.size());
                p.rect_filled(r.expand(8.), 8., GRID);
                p.galley(r.min, galley, GREY);
            }
        }
        // The left half of the screen goes back a page, and the right half forward.
        let screen = ui.max_rect();
        let tapped = ui.interact(screen, ui.id().with("sheet"), Sense::click());
        let turn = tapped
            .interact_pointer_pos()
            .filter(|_| tapped.clicked())
            .map(|pos| pos.x < screen.center().x);
        let error = self.window.app().map(|app| app.error.clone());
        let dismissed = error_strip(ui, &error.unwrap_or_default());
        if dismissed {
            if let Some(app) = self.window.app() {
                app.error.clear();
            }
        } else if let Some(back) = turn {
            self.press_sheet(if back { Press::Left } else { Press::Right });
        }
        if dismissed || turn.is_some() {
            ui.ctx().request_repaint();
        }
    }
}

// Back goes to the start of the section first, unless it only just began.
fn skip_section(app: &mut App, forward: bool) {
    let s = app.songs[app.index].clone();
    let section = s.section(app.clock.t);
    let start = |i: usize| s.bar(s.sections[i].0 - 1);
    if forward {
        if section + 1 < s.sections.len() {
            app.seek(start(section + 1));
        }
    } else if app.clock.t - start(section) > 1.5 {
        app.seek(start(section));
    } else {
        app.seek(start(section.saturating_sub(1)));
    }
}

fn loop_bars(app: &App, chosen: bool) -> (usize, usize) {
    if chosen || app.repeat {
        (app.a, app.b)
    } else {
        let s = &app.songs[app.index];
        toolbar::section_bars(s, s.section(app.clock.t))
    }
}

// Returns where the text to the left of it ends.
fn draw_battery(p: &Painter, battery: Option<battery::Reading>) -> Pos2 {
    let edge = pos2(1000., 30.);
    let Some(reading) = battery else {
        return edge;
    };
    let r = Align2::RIGHT_CENTER.anchor_size(edge, battery::SIZE);
    battery::draw(p, r, reading);
    r.left_center() - vec2(24., 0.)
}

fn draw_music(p: &Painter, app: &App, battery: Option<battery::Reading>) {
    let s = &*app.songs[app.index];
    let guitar = &app.guitars[app.index];
    let clock = app.clock;
    let repeat = app.playback_loop(clock.t);
    let aids = app.aids;

    let right = if app.repeat {
        format!("Loop {}–{}    Speed {}%", app.a, app.b, app.speed)
    } else {
        format!("Speed {}%", app.speed)
    };
    let edge = draw_battery(p, battery);
    let right = label(p, edge, Align2::RIGHT_CENTER, &right, 28., GOLD);
    let section = &s.sections[s.section(clock.t)].1;
    let left = fit(
        p,
        pos2(24., 30.),
        Align2::LEFT_CENTER,
        section,
        28.,
        GOLD,
        300.,
    );
    if aids.visual_metronome {
        let beats = Rect::from_min_max(
            pos2(left.right().max(316.) + 24., 12.),
            pos2(right.left() - 24., 48.),
        );
        view::draw_beats(p, beats, s, clock);
    } else {
        let mut text = format!("Bar {} of {}", current_bar(app), s.bars());
        if guitar.capo > 0 {
            text += &format!("    Capo {}", guitar.capo);
        }
        // In the middle of the screen, or of the space that is left.
        let (from, to) = (left.right() + 24., right.left() - 24.);
        let half = crate::sheet::measure(p, &text, 28.) / 2.;
        let x = if from + half <= to - half {
            512_f32.clamp(from + half, to - half)
        } else {
            (from + to) / 2.
        };
        fit(
            p,
            pos2(x, 30.),
            Align2::CENTER_CENTER,
            &text,
            28.,
            WHITE,
            to - from,
        );
    }

    let (now, next, looping) = view::chord_cues(s, clock.t, repeat);
    let first = if clock.remaining > 0. {
        "Get ready"
    } else {
        "Play"
    };
    let second = if looping { "Loop to" } else { "Next" };
    let second_color = if looping { GOLD } else { WHITE };
    if !aids.hide_chords {
        draw_chord(p, 24., first, s.chords.get(now), guitar, MINT);
        if !aids.hide_next_chord {
            draw_chord(p, 536., second, s.chords.get(next), guitar, second_color);
            p.vline(512., 68.0..=232., Stroke::new(2., GRID));
        }
    }
    let area = Rect::from_min_size(Pos2::ZERO, spread::SCREEN);
    view::draw_handheld(
        p,
        area,
        s,
        clock,
        app.zoom,
        view::Display {
            guitar,
            motion: view::CountInMotion::Stationary,
            repeat,
            aids,
        },
    );
}

fn draw_chord(
    p: &Painter,
    x: f32,
    title: &str,
    chord: Option<&(usize, usize, String)>,
    guitar: &crate::guitar::Guitar,
    color: Color32,
) {
    let left = Align2::LEFT_CENTER;
    let Some((_, _, name)) = chord else {
        label(p, pos2(x, 150.), left, "Final chord", 44., GREY);
        return;
    };
    let (name, shape) = guitar.chord(name);
    label(p, pos2(x, 80.), left, title, 28., color);
    fit(p, pos2(x, 164.), left, name, 128., color, 250.);
    if let Some(shape) = shape {
        view::draw_diagram(p, pos2(x + 358., 140.), 1.3, shape, color);
    }
}

// Section names for buttons too narrow for the full name.
fn short_names(name: &str) -> Vec<String> {
    let mut names = vec![name.to_owned()];
    let words: Vec<_> = name.split_whitespace().collect();
    if let [first, .., last] = words[..]
        && last.chars().all(|c| c.is_ascii_digit())
    {
        names.extend(first.chars().next().map(|c| format!("{c}{last}")));
    } else if let Some(first) = words.first() {
        names.push((*first).to_owned());
        names.push(first.chars().take(3).collect());
    }
    names
}

fn song_map(ui: &mut Ui, r: Rect, app: &mut App) {
    let s = app.songs[app.index].clone();
    let x = |t: f64| r.left() + r.width() * (t / s.duration) as f32;
    let current = s.section(app.clock.t);
    for (i, (_, name)) in s.sections.iter().enumerate() {
        let (first, last) = toolbar::section_bars(&s, i);
        let gap = if last < s.bars() { 3. } else { 0. };
        let block = Rect::from_x_y_ranges(
            x(s.bar(first - 1))..=x(s.bar(last)) - gap,
            r.top()..=r.top() + 96.,
        );
        let (fill, ink) = if i == current {
            (toolbar::SECTION_NOW, WHITE)
        } else {
            (toolbar::SECTION, GREY)
        };
        if button(ui, block, ("section", i), fill).clicked() {
            app.seek(s.bar(first - 1));
        }
        let font = FontId::proportional(26.);
        let galley = short_names(name)
            .into_iter()
            .map(|name| ui.painter().layout_no_wrap(name, font.clone(), ink))
            .find(|galley| galley.size().x <= block.width() - 8.);
        if let Some(galley) = galley {
            let at = block.center() - galley.size() / 2. - vec2(0., 8.);
            ui.painter().galley(at, galley, ink);
        }
    }
    let p = ui.painter();
    if app.repeat {
        let range = Rect::from_x_y_ranges(
            x(s.bar(app.a - 1))..=x(s.bar(app.b)),
            r.top() + 58.0..=r.top() + 96.,
        );
        p.rect_filled(range.with_min_y(range.bottom() - 10.), 4., GOLD);
        p.rect_filled(range.with_max_x(range.left() + 8.), 4., GOLD);
        p.rect_filled(range.with_min_x(range.right() - 8.), 4., GOLD);
    }

    let strip = r.with_min_y(r.top() + 98.);
    let res = ui.interact(strip, ui.id().with("progress"), Sense::click_and_drag());
    let knob = 17.;
    let head = x(app.clock.t).clamp(r.left() + knob, r.right() - knob);
    let track = Rect::from_center_size(strip.center(), vec2(strip.width(), 8.));
    let p = ui.painter();
    p.rect_filled(track, 4., GRID);
    p.rect_filled(track.with_max_x(head), 4., MINT);
    p.circle_filled(pos2(head, track.center().y), knob, WHITE);
    app.scrub(&res, false);
}

fn player(ui: &mut Ui, r: Rect, app: &mut App, chosen: bool) -> (Option<Press>, Option<Page>) {
    let [header, map, transport, practice, sound] = rows(r, [96., 144., 0., 106., 106.]);
    let mut pressed = None;
    let mut page = None;
    let mut press = |res: Response, press| {
        if res.clicked() {
            pressed = Some(press);
        }
    };

    let [songs, sheet, more] = columns(header, [0., 270., 200.]);
    press(button(ui, songs, "songs", GRID), Press::B);
    let p = ui.painter().clone();
    glyph(&p, songs.left_center() + vec2(35., 0.), "B", GREY);
    let title = songs.with_min_x(songs.left() + 66.);
    two_lines(&p, title, "Songs", &app.songs[app.index].title, WHITE);
    press(button(ui, sheet, "sheet", GRID), Press::Select);
    label_with_glyph(&p, sheet, "Chord sheet", "Select", WHITE);
    press(button(ui, more, "options", GRID), Press::Y);
    label_with_glyph(&p, more, "Options", "Y", WHITE);

    song_map(ui, map, app);

    let [prev, left, play, right, next] = columns(transport, [140., 140., 0., 140., 140.]);
    for (r, icon, name, what) in [
        (prev, Icon::Previous, "L1", Press::L1),
        (left, Icon::Left, "◀", Press::Left),
        (right, Icon::Right, "▶", Press::Right),
        (next, Icon::Next, "R1", Press::R1),
    ] {
        press(button(ui, r, name, GRID), what);
        icon.paint(&p, r.center() - vec2(0., 24.), 30., WHITE);
        glyph(&p, r.center() + vec2(0., 36.), name, GREY);
    }
    press(button(ui, play, "play", MINT), Press::A);
    let (icon, name) = if app.playing {
        (Icon::Pause, "Pause")
    } else {
        (Icon::Play, "Play")
    };
    let c = play.center();
    icon.paint(&p, c - vec2(110., 0.), 38., BG);
    label(&p, c - vec2(48., 0.), Align2::LEFT_CENTER, name, 52., BG);
    glyph(&p, c + vec2(140., 0.), "A", BG);

    let [speed, repeat, start, end] = columns(practice, [404., 0., 140., 140.]);
    let Stepper { less, more, value } = stepper(ui, speed, 112.);
    press(less, Press::Down);
    press(more, Press::Up);
    let percent = format!("{}%", app.speed);
    let middle = Align2::CENTER_CENTER;
    label(
        &p,
        value.center() - vec2(0., 16.),
        middle,
        &percent,
        40.,
        WHITE,
    );
    label(
        &p,
        value.center() + vec2(-20., 24.),
        middle,
        "Speed",
        22.,
        GREY,
    );
    arrows(&p, value.center() + vec2(36., 25.), "▲▼", 8., GREY);

    let (fill, ink) = if app.repeat {
        (toolbar::GOLD_FILL, GOLD)
    } else {
        (GRID, WHITE)
    };
    press(button(ui, repeat, "loop", fill), Press::X);
    let (a, b) = loop_bars(app, chosen);
    let title = if app.repeat { "Loop on" } else { "Loop off" };
    let text = repeat
        .shrink2(vec2(18., 0.))
        .with_max_x(repeat.right() - 60.);
    two_lines(&p, text, title, &format!("Bars {a}–{b}"), ink);
    glyph(&p, repeat.right_center() - vec2(34., 0.), "X", ink);
    for (r, title, name, what) in [
        (start, "Start", "L2", Press::L2),
        (end, "End", "R2", Press::R2),
    ] {
        press(button(ui, r, name, GRID), what);
        two_lines(&p, r.with_min_x(r.left() + 14.), title, "here", WHITE);
        glyph(&p, r.right_center() - vec2(34., 0.), name, GREY);
    }

    let [metronome, count, mix, key] = columns(sound, [0.; 4]);
    for (r, name, on) in [
        (metronome, "Metronome", &mut app.mix.metronome.enabled),
        (count, "Count-in", &mut app.mix.count.enabled),
    ] {
        if button(ui, r, name, on_fill(*on)).clicked() {
            *on = !*on;
        }
        label(&p, r.center(), middle, name, 28., on_ink(*on));
    }
    let s = &app.songs[app.index];
    let guitar = &app.guitars[app.index];
    let sounding = match guitar.capo {
        0 => format!("{}, no capo", guitar.sounding_key),
        capo => format!("{}, capo {capo}", guitar.sounding_key),
    };
    let source = app.mix.source_name(!s.instrumentals.is_empty());
    for (r, title, value, tab) in [
        (mix, "Sound", source, Tab::Sound),
        (key, "Key", &*sounding, Tab::Key),
    ] {
        if button(ui, r, title, GRID).clicked() {
            page = Some(Page::Options(tab));
        }
        two_lines(&p, r.shrink2(vec2(18., 0.)), title, value, WHITE);
    }
    (pressed, page)
}

fn list_header(ui: &mut Ui, r: Rect, title: &str, hints: &[(&str, &str)]) -> Option<Press> {
    let [back, _] = columns(r, [300., 0.]);
    let res = button(ui, back, "back", GRID);
    let p = ui.painter();
    glyph(p, back.left_center() + vec2(35., 0.), "B", GREY);
    Icon::Left.paint(p, back.left_center() + vec2(82., 0.), 14., WHITE);
    label(
        p,
        back.left_center() + vec2(112., 0.),
        Align2::LEFT_CENTER,
        title,
        32.,
        WHITE,
    );
    let mut x = r.right() - 8.;
    for (name, text) in hints.iter().rev() {
        if !text.is_empty() {
            let text = label(
                p,
                pos2(x, r.center().y),
                Align2::RIGHT_CENTER,
                text,
                24.,
                GREY,
            );
            x = text.left() - 12.;
        }
        let half = glyph_width(p, name) / 2.;
        glyph(p, pos2(x - half, r.center().y), name, GREY);
        x -= 2. * half + if text.is_empty() { 6. } else { 28. };
    }
    res.clicked().then_some(Press::B)
}

fn songs(ui: &mut Ui, r: Rect, app: &App, selected: usize, reveal: bool) -> Option<usize> {
    let mut chosen = None;
    scroll_rows(ui, r, "songs", |ui| {
        for (i, song) in app.songs.iter().enumerate() {
            let row = next_row(ui, 112., i == selected && reveal);
            let current = i == app.index;
            let fill = if current { on_fill(true) } else { view::PANEL };
            if button(ui, row, i, fill).clicked() {
                chosen = Some(i);
            }
            let p = ui.painter();
            let left = Align2::LEFT_CENTER;
            let at = |y| row.left_center() + vec2(24., y);
            let room = row.width() - 150.;
            fit(p, at(-17.), left, &song.title, 34., on_ink(current), room);
            fit(p, at(24.), left, &song.artist, 24., GREY, room);
            let end = row.right_center() - vec2(24., 0.);
            label(
                p,
                end,
                Align2::RIGHT_CENTER,
                &time(song.duration),
                28.,
                GREY,
            );
            if i == selected {
                outline(p, row);
            }
        }
    });
    chosen
}

// Covers the page, and returns whether to quit once there is an answer. Call this last,
// because later widgets take the touch.
fn quit_dialog(ui: &mut Ui) -> Option<bool> {
    let screen = ui.max_rect();
    ui.interact(screen, ui.id().with("cover"), Sense::click_and_drag());
    let p = ui.painter().clone();
    p.rect_filled(screen, 0., Color32::from_black_alpha(170));
    let r = Rect::from_center_size(screen.center(), vec2(640., 300.));
    p.rect_filled(r, 20., view::PANEL);
    p.rect_stroke(r, 20., Stroke::new(2., GRID), StrokeKind::Inside);
    let [title, buttons] = rows(r.shrink(24.), [0., 120.]);
    let middle = Align2::CENTER_CENTER;
    label(&p, title.center(), middle, "Quit?", 40., WHITE);
    let [cancel, quit] = columns(buttons, [0., 0.]);
    let cancelled = button(ui, cancel, "cancel quitting", GRID).clicked();
    label_with_glyph(&p, cancel, "Cancel", "B", WHITE);
    let confirmed = button(ui, quit, "confirm quitting", toolbar::GOLD_FILL).clicked();
    label_with_glyph(&p, quit, "Quit", "A", GOLD);
    (cancelled || confirmed).then_some(confirmed)
}

// An error covers the bottom row until it's touched. Returns true when it is. Call this
// last, because later widgets take the touch.
fn error_strip(ui: &mut Ui, error: &str) -> bool {
    if error.is_empty() {
        return false;
    }
    let area = ui.max_rect().shrink(16.);
    let r = area.with_min_y(area.bottom() - 106.);
    let res = button(ui, r, "dismiss", toolbar::GOLD_FILL);
    let font = FontId::proportional(22.);
    let text = format!("{error}\nTouch to dismiss");
    let galley = ui.painter().layout(text, font, GOLD, r.width() - 40.);
    let at = r.left_center() + vec2(20., -galley.size().y / 2.);
    ui.painter().with_clip_rect(r).galley(at, galley, GOLD);
    res.clicked()
}

#[cfg(test)]
mod tests;
