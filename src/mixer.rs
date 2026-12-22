use crate::view::{BG, GREY, MINT, WHITE};
use eframe::egui::*;

#[derive(Clone, Copy, PartialEq)]
pub struct Channel {
    pub enabled: bool,
    volume: u8,
}

impl Channel {
    fn gain(self) -> f32 {
        if self.enabled {
            self.volume as f32 / 100.
        } else {
            0.
        }
    }

    fn row(&mut self, ui: &mut Ui, name: &str) {
        ui.horizontal(|ui| {
            let color = if self.enabled { WHITE } else { GREY };
            ui.allocate_ui_with_layout(
                vec2(132., 32.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(132.);
                    ui.checkbox(&mut self.enabled, RichText::new(name).color(color));
                },
            );
            let fill = if self.enabled {
                MINT
            } else {
                Color32::from_rgb(65, 83, 101)
            };
            ui.visuals_mut().selection.bg_fill = fill;
            ui.spacing_mut().slider_width = 230.;
            ui.add(
                Slider::new(&mut self.volume, 0..=100)
                    .show_value(false)
                    .trailing_fill(true),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}%", self.volume))
                        .monospace()
                        .color(color),
                );
            });
        });
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Mixer {
    pub recording: Channel,
    pub chords: Channel,
    pub melody: Channel,
    pub metronome: Channel,
    pub count: Channel,
    master: Channel,
    previous_sources: (bool, bool),
}

impl Default for Mixer {
    fn default() -> Self {
        let on = Channel {
            enabled: true,
            volume: 100,
        };
        let off = Channel {
            enabled: false,
            ..on
        };
        Self {
            recording: on,
            chords: off,
            melody: off,
            metronome: off,
            count: on,
            master: on,
            previous_sources: (true, false),
        }
    }
}

// Snapshot for the audio worker. Master gain applies to every source.
#[derive(Clone, Copy, Default)]
pub struct Levels {
    pub recording: f32,
    pub chords: f32,
    pub melody: f32,
    pub metronome: f32,
    pub count: f32,
}

impl Mixer {
    pub fn levels(self) -> Levels {
        let master = self.master.gain();
        Levels {
            recording: master * self.recording.gain(),
            chords: master * self.chords.gain(),
            melody: master * self.melody.gain(),
            metronome: master * self.metronome.gain(),
            count: master * self.count.gain(),
        }
    }

    pub fn chords_only(self) -> bool {
        !self.recording.enabled && self.chords.enabled
    }

    pub fn toggle_chords_only(&mut self) {
        if self.chords_only() {
            (self.recording.enabled, self.chords.enabled) = self.previous_sources;
        } else {
            self.previous_sources = (self.recording.enabled, self.chords.enabled);
            self.recording.enabled = false;
            self.chords.enabled = true;
        }
    }

    pub fn show(&mut self, ui: &mut Ui, playing: bool) -> bool {
        ui.set_width(448.);
        ui.spacing_mut().item_spacing.y = 8.;
        ui.spacing_mut().button_padding = vec2(10., 6.);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Practice mixer").size(20.).color(WHITE));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Close  Esc").clicked() {
                    ui.close();
                }
            });
        });
        ui.add_space(4.);
        ui.label(RichText::new("ACCOMPANIMENT").size(12.).color(MINT));
        self.recording.row(ui, "Recording");
        self.chords.row(ui, "Synth chords");
        self.melody.row(ui, "Vocal melody");
        ui.separator();
        ui.label(RichText::new("TIMING").size(12.).color(MINT));
        self.metronome.row(ui, "Metronome");
        self.count.row(ui, "Count-in");
        ui.separator();
        self.master.row(ui, "Master");
        ui.add_space(4.);
        ui.horizontal(|ui| {
            let play = ui
                .add(
                    Button::new(RichText::new(if playing { "Pause" } else { "Play" }).color(BG))
                        .min_size(vec2(84., 32.))
                        .fill(MINT),
                )
                .clicked();
            ui.label(RichText::new("Space").color(GREY));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("Reset mix").clicked() {
                    *self = Self::default();
                }
            });
            play
        })
        .inner
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_survive_muting_and_chords_only() {
        let mut mix = Mixer::default();
        mix.chords.enabled = true;
        mix.recording.volume = 40;
        mix.chords.volume = 80;
        mix.melody.enabled = true;
        mix.melody.volume = 60;
        mix.master.volume = 50;
        mix.metronome.enabled = true;
        mix.metronome.volume = 30;
        mix.count.volume = 70;
        mix.toggle_chords_only();
        assert_eq!(mix.levels().recording, 0.);
        assert_eq!(mix.levels().chords, 0.4);
        assert_eq!(mix.levels().melody, 0.3);
        assert_eq!(mix.levels().metronome, 0.15);
        assert_eq!(mix.levels().count, 0.35);
        mix.toggle_chords_only();
        assert_eq!(mix.levels().recording, 0.2);
        assert_eq!(mix.levels().chords, 0.4);
        mix.master.enabled = false;
        let levels = mix.levels();
        assert_eq!(
            [
                levels.recording,
                levels.chords,
                levels.melody,
                levels.metronome,
                levels.count
            ],
            [0.; 5]
        );
        mix.master.enabled = true;
        assert_eq!(mix.levels().recording, 0.2);
    }
}
