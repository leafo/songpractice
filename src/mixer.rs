use crate::view::{BG, GREY, GRID, MINT, WHITE};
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
                vec2(128., 32.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.set_min_width(128.);
                    if self.enabled {
                        let widgets = &mut ui.visuals_mut().widgets;
                        for w in [
                            &mut widgets.inactive,
                            &mut widgets.hovered,
                            &mut widgets.active,
                        ] {
                            w.bg_fill = MINT;
                            w.fg_stroke.color = BG;
                        }
                    }
                    ui.checkbox(&mut self.enabled, RichText::new(name).color(color));
                },
            );
            let fill = if self.enabled {
                MINT
            } else {
                Color32::from_rgb(65, 83, 101)
            };
            ui.visuals_mut().selection.bg_fill = fill;
            ui.spacing_mut().slider_width = 164.;
            ui.add(
                Slider::new(&mut self.volume, 0..=100)
                    .show_value(false)
                    .handle_shape(style::HandleShape::Circle)
                    .trailing_fill(true),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{}%", self.volume)).color(color));
            });
        });
    }
}

// Recording, synth chords, vocal melody.
const SOURCES: [(&str, [bool; 3]); 4] = [
    ("Recording", [true, false, false]),
    ("Recording + chords", [true, true, false]),
    ("Chords only", [false, true, false]),
    ("Chords + melody", [false, true, true]),
];

#[derive(Clone, Copy, PartialEq)]
pub struct Mixer {
    pub recording: Channel,
    pub chords: Channel,
    pub melody: Channel,
    pub instrumental: Channel,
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
            instrumental: off,
            metronome: off,
            count: on,
            master: on,
            previous_sources: (true, false),
        }
    }
}

#[derive(Clone, Copy, Default, serde::Serialize, serde::Deserialize)]
pub struct Levels {
    pub recording: f32,
    pub chords: f32,
    pub melody: f32,
    #[serde(default)]
    pub instrumental: f32,
    pub metronome: f32,
    pub count: f32,
}

impl Mixer {
    pub fn levels(self) -> Levels {
        self.levels_with_master(self.master.gain())
    }

    pub fn export_levels(self) -> Levels {
        self.levels_with_master(1.)
    }

    fn levels_with_master(self, master: f32) -> Levels {
        Levels {
            recording: master * self.recording.gain(),
            chords: master * self.chords.gain(),
            melody: master * self.melody.gain(),
            instrumental: master * self.instrumental.gain(),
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

    fn sources(&self) -> [bool; 3] {
        [self.recording, self.chords, self.melody].map(|c| c.enabled)
    }

    pub fn source_name(&self) -> &'static str {
        if self.instrumental.enabled {
            return "Custom mix";
        }
        SOURCES
            .iter()
            .find(|(_, on)| *on == self.sources())
            .map_or("Custom mix", |(name, _)| name)
    }

    fn select_sources(&mut self, [recording, chords, melody]: [bool; 3]) {
        // The C key restores the sources that were on before chords were isolated.
        if !recording && chords {
            if !self.chords_only() {
                self.toggle_chords_only();
            }
        } else {
            self.recording.enabled = recording;
            self.chords.enabled = chords;
        }
        self.melody.enabled = melody;
        self.instrumental.enabled = false;
    }

    pub fn show(&mut self, ui: &mut Ui, has_instrumentals: bool) {
        ui.spacing_mut().item_spacing.y = 4.;
        Grid::new("sources").spacing([6., 6.]).show(ui, |ui| {
            for (i, (name, on)) in SOURCES.into_iter().enumerate() {
                let (fill, ink) = if !self.instrumental.enabled && on == self.sources() {
                    (Color32::from_rgb(32, 83, 81), MINT)
                } else {
                    (GRID, WHITE)
                };
                let button = Button::new(RichText::new(name).color(ink)).fill(fill);
                if ui.add_sized([177., 36.], button).clicked() {
                    self.select_sources(on);
                }
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        ui.add_space(4.);
        self.recording.row(ui, "Recording");
        self.chords.row(ui, "Synth chords");
        self.melody.row(ui, "Vocal melody");
        if has_instrumentals || self.instrumental.enabled {
            self.instrumental.row(ui, "Instrumental");
        }
        ui.separator();
        self.metronome.row(ui, "Metronome");
        self.count.row(ui, "Count-in");
        ui.separator();
        self.master.row(ui, "Master");
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if ui.button("Reset mix").clicked() {
                *self = Self::default();
            }
        });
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
        mix.instrumental.enabled = true;
        mix.instrumental.volume = 40;
        mix.master.volume = 50;
        mix.metronome.enabled = true;
        mix.metronome.volume = 30;
        mix.count.volume = 70;
        mix.toggle_chords_only();
        assert_eq!(mix.levels().recording, 0.);
        assert_eq!(mix.levels().chords, 0.4);
        assert_eq!(mix.levels().melody, 0.3);
        assert_eq!(mix.levels().instrumental, 0.2);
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
        assert_eq!(levels.instrumental, 0.);
        let export = mix.export_levels();
        assert_eq!(export.instrumental, 0.4);
        assert_eq!(export.recording, 0.4);
        assert_eq!(export.chords, 0.8);
        assert_eq!(export.melody, 0.6);
        assert_eq!(export.metronome, 0.3);
        assert_eq!(export.count, 0.7);
        mix.master.enabled = true;
        assert_eq!(mix.levels().recording, 0.2);
    }
}
