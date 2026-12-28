// Tunes the open strings of a guitar.
use super::{
    controls::*,
    listen::{Listener, Pitch, STEP},
};
use crate::{
    toolbar::GOLD_FILL,
    view::{GOLD, GREY, GRID, MINT, WHITE},
};
use egui::*;
use std::collections::VecDeque;

// Names and MIDI notes in standard tuning.
const STRINGS: [(&str, u8); 6] = [
    ("E", 40),
    ("A", 45),
    ("D", 50),
    ("G", 55),
    ("B", 59),
    ("E", 64),
];
// Within this many cents a string is in tune.
const CLOSE: f32 = 3.;

fn frequency(string: usize) -> f32 {
    440. * 2_f32.powf((f32::from(STRINGS[string].1) - 69.) / 12.)
}

// Turns pitches into a steady note.
#[derive(Default)]
struct Follow {
    recent: VecDeque<f32>,
    // Pitches to ignore. A string sounds sharp just after it is plucked.
    wait: usize,
    level: f32,
    silent: usize,
    // As a MIDI note with a fraction.
    note: Option<f32>,
}

impl Follow {
    fn add(&mut self, pitch: Option<Pitch>) {
        const SETTLE: usize = 7;
        const RECENT: usize = 5;
        const HOLD: usize = 30;
        let Some(pitch) = pitch else {
            self.silent += 1;
            if self.silent == 2 {
                self.recent.clear();
                self.level = f32::NEG_INFINITY;
            }
            if self.silent > HOLD {
                self.note = None;
            }
            return;
        };
        self.silent = 0;
        let note = 69. + 12. * (pitch.hz / 440.).log2();
        let plucked = pitch.level > self.level + 6.;
        let jumped = self
            .recent
            .back()
            .is_some_and(|old| (old - note).abs() > 0.8);
        if plucked || jumped {
            self.recent.clear();
            self.wait = SETTLE;
        }
        // The pitch bends when a hand mutes the string.
        let muted = pitch.level < self.level - 3.;
        self.level = pitch.level;
        if muted {
            return;
        }
        self.recent.push_back(note);
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        if self.recent.len() > RECENT {
            self.recent.pop_front();
        }
        let mut sorted: Vec<_> = self.recent.iter().copied().collect();
        sorted.sort_by(f32::total_cmp);
        self.note = Some(sorted[sorted.len() / 2]);
    }
}

pub struct Tuner {
    // The string to tune. Without one, it is the nearest to the sound.
    pub chosen: Option<usize>,
    follow: Follow,
    listener: Option<Listener>,
    failed: bool,
}

impl Tuner {
    pub fn new(listener: Option<Listener>) -> Self {
        Self {
            chosen: None,
            follow: Follow {
                level: f32::NEG_INFINITY,
                ..Default::default()
            },
            listener,
            failed: false,
        }
    }

    pub fn update(&mut self) {
        let Some(listener) = &self.listener else {
            return;
        };
        for heard in listener.heard.try_iter() {
            match heard {
                Ok(pitch) => {
                    self.failed = false;
                    self.follow.add(pitch);
                }
                Err(e) => {
                    if !self.failed {
                        eprintln!("No microphone: {e}");
                    }
                    self.failed = true;
                }
            }
        }
    }

    pub fn string(&self) -> Option<usize> {
        self.chosen.or_else(|| {
            let note = self.follow.note?;
            let distance = |i: &usize| (f32::from(STRINGS[*i].1) - note).abs();
            (0..STRINGS.len()).min_by(|a, b| distance(a).total_cmp(&distance(b)))
        })
    }

    pub fn hears(&self) -> bool {
        self.follow.note.is_some()
    }

    fn cents(&self) -> Option<f32> {
        let string = self.string()?;
        Some(100. * (self.follow.note? - f32::from(STRINGS[string].1)))
    }

    pub fn choose_beside(&mut self, next: bool) {
        let last = STRINGS.len() - 1;
        self.chosen = Some(match (self.string(), next) {
            (Some(string), true) => (string + 1).min(last),
            (Some(string), false) => string.saturating_sub(1),
            (None, true) => 0,
            (None, false) => last,
        });
    }

    pub fn play(&mut self) {
        if let (Some(listener), Some(string)) = (&self.listener, self.string()) {
            listener.play(frequency(string));
        }
    }

    pub fn draw(&self, ui: &Ui) {
        let p = ui.painter();
        let middle = Align2::CENTER_CENTER;
        ui.ctx().request_repaint_after(STEP);
        label(p, pos2(24., 30.), Align2::LEFT_CENTER, "Tuner", 28., GOLD);
        if self.failed {
            let text = "No microphone";
            label(p, ui.max_rect().center(), middle, text, 40., GREY);
            return;
        }
        let cents = self.cents();
        let ink = match cents {
            Some(cents) if cents.abs() <= CLOSE => MINT,
            Some(_) => GOLD,
            None => GREY,
        };
        if let Some(string) = self.string() {
            let name = STRINGS[string].0;
            let ink = if cents.is_some() { ink } else { GRID };
            label(p, pos2(512., 250.), middle, name, 300., ink);
        }
        if let Some(cents) = cents {
            let text = match cents.round() as i32 {
                0 => "0 cents".into(),
                cents => format!("{cents:+} cents"),
            };
            label(p, pos2(512., 460.), middle, &text, 48., ink);
        }
        // 50 cents to either side.
        let at = |cents: f32| 512. + cents * 8.8;
        let y = 610.;
        for tick in -10..=10 {
            let x = at(tick as f32 * 5.);
            let (height, width) = match tick {
                0 => (70., 6.),
                _ if tick % 2 == 0 => (34., 3.),
                _ => (18., 3.),
            };
            let r = Rect::from_center_size(pos2(x, y), vec2(width, height));
            p.rect_filled(r, 1., if tick == 0 { GREY } else { GRID });
        }
        for (cents, text) in [(-50., "-50"), (0., "0"), (50., "+50")] {
            label(p, pos2(at(cents), y + 68.), middle, text, 28., GREY);
        }
        let id = Id::new("needle");
        if let Some(cents) = cents {
            let shown = ui
                .ctx()
                .animate_value_with_time(id, cents.clamp(-50., 50.), 0.12);
            let r = Rect::from_center_size(pos2(at(shown), y), vec2(14., 110.));
            p.rect_filled(r, 7., ink);
        }
    }

    // The strings and what to do with them. Returns the string that was touched.
    pub fn strings(&self, ui: &mut Ui, area: Rect) -> Option<usize> {
        let mut touched = None;
        let current = self.string();
        for (i, r) in columns(area, [0.; 6]).into_iter().enumerate() {
            let chosen = self.chosen == Some(i);
            if button(ui, r, i, on_fill(chosen)).clicked() {
                touched = Some(i);
            }
            let p = ui.painter();
            let middle = Align2::CENTER_CENTER;
            let c = r.center();
            let ink = on_ink(current == Some(i));
            label(p, c - vec2(0., 24.), middle, STRINGS[i].0, 88., ink);
            let hz = format!("{:.1} Hz", frequency(i));
            label(p, c + vec2(0., 54.), middle, &hz, 24., GREY);
        }
        touched
    }

    pub fn note_fill(&self) -> Color32 {
        if self.string().is_some() {
            GOLD_FILL
        } else {
            GRID
        }
    }

    pub fn note_ink(&self) -> Color32 {
        if self.string().is_some() { GOLD } else { WHITE }
    }
}

#[cfg(test)]
impl Tuner {
    pub fn hear(&mut self, hz: f32, times: usize) {
        for _ in 0..times {
            self.follow.add(Some(Pitch { hz, level: -20. }));
        }
    }

    pub fn hear_nothing(&mut self, times: usize) {
        for _ in 0..times {
            self.follow.add(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_the_nearest_string_once_the_note_is_steady() {
        let mut tuner = Tuner::new(None);
        tuner.hear(82.9, 3);
        assert_eq!(tuner.string(), None);
        tuner.hear(81.72, 8);
        assert_eq!(tuner.string(), Some(0));
        assert!((tuner.cents().unwrap() + 14.5).abs() < 0.5);
        // The last note stays for a moment.
        tuner.hear_nothing(10);
        assert_eq!(tuner.string(), Some(0));
        tuner.hear_nothing(30);
        assert_eq!(tuner.string(), None);
        for i in 0..6 {
            tuner.hear(frequency(i), 12);
            assert_eq!(tuner.string(), Some(i));
            assert!(tuner.cents().unwrap().abs() < 0.1);
        }
        // A string that is far off is still the chosen one.
        tuner.chosen = Some(5);
        tuner.hear(293.66, 12);
        assert!((tuner.cents().unwrap() + 200.).abs() < 0.1);
    }

    #[test]
    fn jumping_pitches_show_nothing() {
        let mut tuner = Tuner::new(None);
        for _ in 0..20 {
            tuner.hear(110., 2);
            tuner.hear(146.83, 2);
        }
        assert_eq!(tuner.string(), None);
    }
}
