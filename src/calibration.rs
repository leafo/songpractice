// Measures the audio delay from taps. Taps to the click include the delay of the
// keyboard or touch screen and the player's own habit, and so do taps to the flash.
// The difference is how much later the sound arrives than the picture.
use crate::{
    audio::Clock,
    mixer::Levels,
    settings::MAX_AUDIO_DELAY,
    song::Song,
    toolbar::Stepper,
    view::{BG, GOLD, GREY, GRID, MINT, WHITE},
};
use egui::*;
use std::sync::Arc;

const BEAT: f64 = 0.75;
const BEATS: usize = 40;
// The first taps are for finding the beat.
const SKIPPED: usize = 4;
const TAPS: usize = 16;
// Taps up to this many seconds before a beat belong to it. The rest are late.
const EARLY: f64 = 0.2;
// The largest typical distance from the middle tap, in seconds.
const MAX_SPREAD: f64 = 0.05;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    Sound,
    Flash,
    Check,
}

pub enum Action {
    Save(usize),
    Cancel,
}

pub struct Calibration {
    pub song: Arc<Song>,
    // The song's position to return to.
    pub resume: Clock,
    step: Step,
    taps: Vec<f64>,
    sound: f64,
    delay: usize,
    uneven: bool,
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let n = values.len();
    (values[(n - 1) / 2] + values[n / 2]) / 2.
}

impl Calibration {
    pub fn new(resume: Clock) -> Self {
        Self {
            song: Arc::new(Song::metronome(BEAT, BEATS)),
            resume,
            step: Step::Sound,
            taps: vec![],
            sound: 0.,
            delay: 0,
            uneven: false,
        }
    }

    pub fn levels(&self) -> Levels {
        Levels {
            metronome: if self.step == Step::Flash { 0. } else { 1. },
            ..Levels::default()
        }
    }

    pub fn delay(&self) -> usize {
        self.delay
    }

    fn restart(&mut self) {
        self.step = Step::Sound;
        self.taps.clear();
        self.delay = 0;
    }

    fn tap(&mut self, t: f64) {
        self.uneven = false;
        self.taps.push((t + EARLY).rem_euclid(BEAT) - EARLY);
        if self.taps.len() < TAPS {
            return;
        }
        let mut taps = self.taps.split_off(SKIPPED);
        self.taps.clear();
        let middle = median(&mut taps);
        let mut distances: Vec<_> = taps.iter().map(|tap| (tap - middle).abs()).collect();
        if median(&mut distances) > MAX_SPREAD {
            self.restart();
            self.uneven = true;
        } else if self.step == Step::Sound {
            self.sound = middle;
            self.step = Step::Flash;
        } else {
            let delay = ((self.sound - middle) * 1000.).round().max(0.);
            self.delay = (delay as usize).min(MAX_AUDIO_DELAY);
            self.step = Step::Check;
        }
    }

    // `t` is the position in the metronome, or None before it starts.
    pub fn show(&mut self, ui: &mut Ui, t: Option<f64>) -> Option<Action> {
        let (tapped, escape) = ui.input(|i| {
            let key = |wanted| {
                i.events.iter().any(|event| {
                    matches!(event,
                        Event::Key { key, pressed: true, repeat: false, .. } if *key == wanted
                    )
                })
            };
            (
                key(Key::Space) || i.pointer.primary_pressed(),
                key(Key::Escape),
            )
        });
        if escape {
            return Some(Action::Cancel);
        }
        if let Some(t) = t.filter(|_| tapped && self.step != Step::Check) {
            self.tap(t);
        }

        let mut action = None;
        let (title, text) = match self.step {
            Step::Sound => (
                "1. Tap to the click",
                if cfg!(feature = "sdl-host") {
                    "Press A or tap the screen each time you hear the click."
                } else {
                    "Press Space or tap the screen each time you hear the click."
                },
            ),
            Step::Flash => (
                "2. Tap to the flash",
                "Now without sound. Tap the same way each time the circle lights up.",
            ),
            Step::Check => (
                "3. Check the result",
                "The click and the flash should come together. Adjust the delay if they don't.",
            ),
        };
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.12);
            ui.label(RichText::new(title).size(34.).color(WHITE));
            ui.add_space(8.);
            ui.label(RichText::new(text).size(18.).color(GREY));
            ui.add_space(28.);
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(200.), Sense::hover());
            let light = t
                .filter(|_| self.step != Step::Sound)
                .map_or(0., |t| 1. - t.rem_euclid(BEAT) / 0.2);
            ui.painter().circle_filled(
                rect.center(),
                90.,
                GRID.lerp_to_gamma(GOLD, light.max(0.) as f32),
            );
            ui.add_space(28.);
            if self.step == Step::Check {
                ui.allocate_ui(vec2(116., 32.), |ui| {
                    Stepper::AudioDelay.show(ui, &mut self.delay, 0..=MAX_AUDIO_DELAY);
                });
                ui.add_space(20.);
                let save = Button::new(RichText::new("Save").size(18.).color(BG)).fill(MINT);
                // The handheld's A button.
                let enter = cfg!(feature = "sdl-host") && ui.input(|i| i.key_pressed(Key::Enter));
                if ui.add_sized([180., 44.], save).clicked() || enter {
                    action = Some(Action::Save(self.delay));
                }
                ui.add_space(8.);
                if ui
                    .add_sized([180., 40.], Button::new("Try again"))
                    .clicked()
                {
                    self.restart();
                }
            } else {
                let (text, color) = if self.uneven {
                    ("Those taps were too uneven. Try again.".into(), GOLD)
                } else {
                    (format!("{} / {TAPS}", self.taps.len()), MINT)
                };
                ui.label(RichText::new(text).size(20.).color(color));
                ui.add_space(20.);
            }
            ui.add_space(8.);
            if ui.add_sized([180., 40.], Button::new("Cancel")).clicked() {
                action = Some(Action::Cancel);
            }
        });
        action
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Taps on every beat, late by `offset` and up to 20 ms uneven.
    fn tap_along(calibration: &mut Calibration, offset: f64) {
        for i in 0..TAPS {
            let uneven = [0., 0.02, -0.02, 0.01][i % 4];
            calibration.tap(BEAT * (i + 3) as f64 + offset + uneven);
        }
    }

    #[test]
    fn delay_is_the_difference_between_click_and_flash_taps() {
        // The input delay and the player's habit, then the audio delay.
        for (habit, audio) in [(0.04, 0.23), (-0.03, 0.08), (0.02, 0.45), (0., 0.)] {
            let mut calibration = Calibration::new(Clock::default());
            tap_along(&mut calibration, habit + audio);
            assert_eq!(calibration.step, Step::Flash);
            tap_along(&mut calibration, habit);
            assert_eq!(calibration.step, Step::Check);
            assert_eq!(calibration.delay, (audio * 1000.).round() as usize);
        }
    }

    #[test]
    fn stray_taps_are_ignored_and_uneven_taps_start_again() {
        let mut calibration = Calibration::new(Clock::default());
        for i in 0..TAPS {
            let stray = if i % 7 == 3 { 0.3 } else { 0. };
            calibration.tap(BEAT * i as f64 + 0.1 + stray);
        }
        assert_eq!(calibration.step, Step::Flash);
        assert!((calibration.sound - 0.1).abs() < 0.001);
        for i in 0..TAPS {
            calibration.tap(0.61 * i as f64);
        }
        assert!(calibration.step == Step::Sound && calibration.uneven);
    }
}
