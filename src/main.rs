mod audio;
mod export;
mod mixer;
mod song;
mod synth;
mod view;
use anyhow::{Context as _, Result, ensure};
use audio::{Audio, Clock, Play};
use eframe::egui::*;
use mixer::Mixer;
use song::Song;
use std::{path::PathBuf, sync::Arc};
use view::{BG, GOLD, GREY, MINT, WHITE};

fn library() -> Result<Vec<Arc<Song>>> {
    let dir = PathBuf::from(if std::path::Path::new("songs").is_dir() {
        "."
    } else {
        env!("CARGO_MANIFEST_DIR")
    })
    .join("songs");
    let mut paths = std::fs::read_dir(dir)?
        .map(|e| e.map(|e| e.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    paths.retain(|p| p.extension().is_some_and(|x| x == "json"));
    paths.sort();
    ensure!(!paths.is_empty(), "No song files found");
    paths.iter().map(|p| Song::load(p).map(Arc::new)).collect()
}
fn check_song(path: &std::path::Path) -> Result<()> {
    let song = Song::load(path)?;
    ensure!(
        !song.title.trim().is_empty() && !song.key.trim().is_empty(),
        "Missing title or key"
    );
    ensure!(
        song.lyrics
            .windows(2)
            .all(|pair| pair[0].times.last().unwrap() <= &pair[1].times[0]),
        "Overlapping lyric lines. Check the previous release and the next entrance."
    );
    ensure!(
        song.notes.windows(2).all(|pair| pair[0].0 <= pair[1].0),
        "Sort notes by start time"
    );
    let samples = audio::decode(&song.audio).with_context(|| song.audio.display().to_string())?;
    let seconds = samples.len() as f64 / (2 * audio::RATE) as f64;
    ensure!(
        (seconds - song.duration).abs() <= 0.05,
        "Decoded {:.3} s but chart specifies {:.3} s. Check the recording and count-in offset.",
        seconds,
        song.duration
    );
    println!(
        "{} — {:.3} s, {} bars, {} chord events, {} lyric lines, {} notes",
        song.title,
        seconds,
        song.grid.len().div_ceil(song.beats_per_bar),
        song.chords.len(),
        song.lyrics.len(),
        song.notes.len()
    );
    Ok(())
}
fn main() -> Result<()> {
    let args = std::env::args().collect::<Vec<_>>();
    if args.get(1).is_some_and(|a| a == "--check") {
        ensure!(
            args.len() >= 3,
            "Usage: songpractice --check SONG.json [SONG.json …]"
        );
        for path in &args[2..] {
            check_song(path.as_ref()).with_context(|| path.clone())?;
        }
        return Ok(());
    }
    if args.len() > 1 {
        ensure!(
            matches!(args[1].as_str(), "--export" | "--snapshot") && (4..=5).contains(&args.len()),
            "Usage: songpractice [--check SONG.json … | --export SONG.json OUTPUT.mp4 [length] | --snapshot SONG.json OUTPUT.png [position]]"
        );
        return export::render(
            Arc::new(Song::load(args[2].as_ref())?),
            args[3].as_ref(),
            args.get(4).map(|a| a.parse()).transpose()?,
            args[1] == "--snapshot",
        );
    }
    let songs = library()?;
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_inner_size([1280., 850.])
            .with_min_inner_size([960., 680.]),
        ..Default::default()
    };
    eframe::run_native(
        "Song Practice",
        options,
        Box::new(move |cc| {
            view::setup(&cc.egui_ctx);
            Ok(Box::new(App::new(songs)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
fn time(t: f64) -> String {
    format!("{}:{:02}", t as u32 / 60, t as u32 % 60)
}
struct App {
    songs: Vec<Arc<Song>>,
    index: usize,
    audio: Audio,
    clock: Clock,
    playing: bool,
    show_shortcuts: bool,
    show_mixer: bool,
    mix: Mixer,
    speed: u32,
    zoom: f32,
    repeat: bool,
    a: usize,
    b: usize,
    error: String,
    resume: bool,
    grid_drag: Option<(f64, f32)>,
    export: Option<(std::process::Child, PathBuf)>,
    message: String,
}
impl App {
    fn new(songs: Vec<Arc<Song>>) -> Self {
        let b = songs[0].sections.get(1).map_or(1, |e| e.0 - 1);
        Self {
            songs,
            index: 0,
            audio: Audio::new(),
            clock: Clock::default(),
            playing: false,
            show_shortcuts: false,
            show_mixer: false,
            mix: Mixer::default(),
            speed: 100,
            zoom: 1.,
            repeat: false,
            a: 1,
            b,
            error: String::new(),
            resume: false,
            grid_drag: None,
            export: None,
            message: String::new(),
        }
    }
    fn playback_loop(&self, start: f64) -> Option<(f64, f64)> {
        let s = &self.songs[self.index];
        // The first pass may include a lead-in. Past the loop, play through to the end.
        (self.repeat && start < s.bar(self.b)).then(|| (s.bar(self.a - 1), s.bar(self.b)))
    }
    fn play(&mut self, count: bool) {
        let s = self.songs[self.index].clone();
        let mut start = self.clock.t;
        if start >= s.duration - 0.001 {
            start = 0.;
        }
        self.clock = Clock {
            t: start,
            remaining: if count { s.count(start) } else { 0. },
            done: false,
        };
        self.error.clear();
        self.playing = true;
        self.audio.set_levels(self.mix.levels());
        self.audio.send(Some(Play {
            song: s,
            start,
            count,
            speed: self.speed as f64 / 100.,
            repeat: self.playback_loop(start),
        }));
    }
    fn pause(&mut self) {
        self.playing = false;
        self.clock.remaining = 0.;
        self.audio.send(None);
    }
    fn play_pause(&mut self, ctrl: bool) {
        if ctrl && self.repeat {
            self.clock.t = self.songs[self.index].bar(self.a - 1);
            self.play(self.mix.count.enabled)
        } else if self.playing {
            self.pause()
        } else {
            self.play(self.mix.count.enabled)
        }
    }
    fn seek(&mut self, t: f64) {
        let s = &self.songs[self.index];
        self.clock.t = t.clamp(0., s.duration);
        if self.playing {
            self.play(false)
        }
    }
    fn toggle_loop(&mut self) {
        self.repeat = !self.repeat;
        if self.repeat {
            self.clock.t = self.songs[self.index].bar(self.a - 1);
        }
        if self.playing {
            self.play(false)
        }
    }
    fn start_export(&mut self) -> Result<()> {
        let song = &self.songs[self.index];
        let dir = song.path.parent().unwrap().join("../exports");
        std::fs::create_dir_all(&dir)?;
        let stem = song.path.file_stem().unwrap().to_string_lossy();
        let mut output = dir.join(format!("{stem}.mp4"));
        let mut n = 2;
        while output.exists() {
            output = dir.join(format!("{stem}-{n}.mp4"));
            n += 1;
        }
        let child = std::process::Command::new(std::env::current_exe()?)
            .arg("--export")
            .arg(&song.path)
            .arg(&output)
            .spawn()?;
        self.export = Some((child, output));
        self.message.clear();
        Ok(())
    }
    // The progress strip seeks absolutely. On the grid the music moves with the pointer.
    fn scrub(&mut self, res: &Response, grid: bool) {
        let r = res.rect;
        if res.drag_started_by(PointerButton::Primary) {
            self.resume = self.playing;
            self.pause();
            if grid {
                self.grid_drag = res
                    .ctx
                    .input(|i| i.pointer.press_origin())
                    .map(|p| (self.clock.t, p.x));
            }
        }
        if (res.clicked()
            || res.dragged_by(PointerButton::Primary)
            || res.drag_stopped_by(PointerButton::Primary))
            && let Some(pt) = res.interact_pointer_pos()
        {
            let s = &self.songs[self.index];
            let fraction = (pt.x - r.left()) / r.width();
            if !grid {
                self.seek(f64::from(fraction) * s.duration);
            } else if let Some((start, x)) = self.grid_drag {
                self.seek(view::drag_time(s, start, (pt.x - x) / r.width(), self.zoom));
            } else if res.clicked() {
                self.seek(view::time_at(s, self.clock.t, fraction, self.zoom));
            }
        }
        if res.drag_stopped() {
            self.grid_drag = None;
            if std::mem::take(&mut self.resume)
                && self.clock.t < self.songs[self.index].duration - 0.001
            {
                self.play(false);
            }
        }
    }
    fn handle_shortcuts(&mut self, ui: &Ui, s: &Song, bar: usize) {
        let key = |k| ui.ctx().input_mut(|i| i.consume_key(Modifiers::NONE, k));
        if ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Space)) {
            self.play_pause(true)
        } else if key(Key::Space) {
            self.play_pause(false)
        }
        if key(Key::C) {
            self.mix.toggle_chords_only();
        }
        if key(Key::V) {
            self.mix.melody.enabled = !self.mix.melody.enabled;
        }
        if key(Key::M) {
            self.mix.metronome.enabled = !self.mix.metronome.enabled;
        }
        if key(Key::L) {
            self.toggle_loop()
        }
        if key(Key::Home) {
            self.seek(0.)
        }
        if key(Key::ArrowLeft) {
            self.seek(s.bar(bar.saturating_sub(2)))
        }
        if key(Key::ArrowRight) {
            self.seek(s.bar(bar))
        }
        if key(Key::ArrowDown) {
            self.speed = (self.speed - 5).max(40)
        }
        if key(Key::ArrowUp) {
            self.speed = (self.speed + 5).min(125)
        }
        if key(Key::F) {
            ui.ctx().send_viewport_cmd(ViewportCommand::Fullscreen(
                !ui.ctx().input(|i| i.viewport().fullscreen.unwrap_or(false)),
            ))
        }
    }
    fn controls(&mut self, ui: &mut Ui) -> usize {
        let mut selected = self.index;
        let s = self.songs[self.index].clone();
        let active = s.section(self.clock.t);
        let bar = (s.beat(self.clock.t).max(0.) as usize / s.beats_per_bar + 1)
            .min(s.grid.len().div_ceil(s.beats_per_bar));
        let old_speed = self.speed;
        if !self.show_shortcuts && !self.show_mixer && !ui.ctx().egui_wants_keyboard_input() {
            self.handle_shortcuts(ui, &s, bar);
        }
        ui.spacing_mut().interact_size.y = 32.;
        ui.spacing_mut().button_padding = vec2(11., 6.);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("SONG PRACTICE").color(MINT).size(16.))
                .on_hover_text("F1 for keyboard shortcuts");
            ui.separator();
            ui.allocate_ui(vec2(220., 32.), |ui| {
                ComboBox::from_id_salt("songs")
                    .width(220.)
                    .truncate()
                    .selected_text(&s.title)
                    .show_ui(ui, |ui| {
                        for (i, s) in self.songs.iter().enumerate() {
                            ui.selectable_value(&mut selected, i, &s.title);
                        }
                    });
            });
            ui.add_sized(
                [122., 32.],
                Label::new(RichText::new(&s.artist).color(GREY)).truncate(),
            );
            ui.separator();
            ui.allocate_ui(vec2(122., 32.), |ui| {
                ComboBox::from_id_salt("sections")
                    .width(122.)
                    .truncate()
                    .selected_text(&s.sections[active].1)
                    .show_ui(ui, |ui| {
                        for (i, (b, name)) in s.sections.iter().enumerate() {
                            if ui
                                .selectable_label(i == active, format!("{b:02}    {name}"))
                                .clicked()
                            {
                                self.seek(s.bar(b - 1));
                            }
                        }
                    });
            });
            if ui.button("Loop section").clicked() {
                self.a = s.sections[active].0;
                self.b = s
                    .sections
                    .get(active + 1)
                    .map_or(s.grid.len().div_ceil(s.beats_per_bar), |x| x.0 - 1);
                self.repeat = false;
                self.toggle_loop()
            }
            if ui.button("Mixer").on_hover_text("F2").clicked() {
                self.show_mixer = true;
            }
            if ui
                .checkbox(&mut self.mix.chords_only(), "Chords only")
                .on_hover_text("C · Isolate synth chords or restore the previous mix")
                .changed()
            {
                self.mix.toggle_chords_only();
            }
            if ui
                .add_enabled(
                    self.export.is_none(),
                    Button::new(if self.export.is_some() {
                        "Exporting…"
                    } else {
                        "Export MP4"
                    }),
                )
                .on_hover_text("Full song at original speed with a count-in, saved in exports/")
                .clicked()
                && let Err(e) = self.start_export()
            {
                self.message = e.to_string()
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("+").clicked() {
                    self.zoom = (self.zoom + 0.2).min(2.)
                }
                ui.label(format!("Zoom {:.0}%", self.zoom * 100.));
                if ui.button("−").clicked() {
                    self.zoom = (self.zoom - 0.2).max(0.8)
                }
            });
        });
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(
                    Button::new(
                        RichText::new(if self.playing { "Pause" } else { "Play" })
                            .color(BG)
                            .size(17.),
                    )
                    .min_size(vec2(84., 34.))
                    .fill(MINT),
                )
                .on_hover_text(if self.repeat {
                    "Space to play or pause\nCtrl+Space or Ctrl+click to play from the loop start"
                } else {
                    "Space to play or pause"
                })
                .clicked()
            {
                self.play_pause(ui.input(|i| i.modifiers.ctrl))
            }
            if ui.button("Restart").on_hover_text("Home").clicked() {
                self.seek(0.)
            }
            ui.checkbox(&mut self.mix.count.enabled, "Count-in");
            ui.checkbox(&mut self.mix.metronome.enabled, "Metronome")
                .on_hover_text("M");
            ui.separator();
            if ui.button("−5").clicked() {
                self.speed = (self.speed - 5).max(40)
            }
            ComboBox::from_id_salt("speed")
                .width(76.)
                .selected_text(format!("{}%", self.speed))
                .show_ui(ui, |ui| {
                    for x in [40, 50, 60, 70, 75, 80, 90, 100, 110, 125] {
                        ui.selectable_value(&mut self.speed, x, format!("{x}%"));
                    }
                });
            if ui.button("+5").clicked() {
                self.speed = (self.speed + 5).min(125)
            }
            ui.separator();
            let old = (self.a, self.b);
            ui.label("Bars");
            ui.add(DragValue::new(&mut self.a).range(1..=self.b));
            ui.label("to");
            ui.add(
                DragValue::new(&mut self.b).range(self.a..=s.grid.len().div_ceil(s.beats_per_bar)),
            );
            if ui
                .selectable_label(
                    self.repeat,
                    if self.repeat { "Loop on" } else { "Loop off" },
                )
                .on_hover_text("L")
                .clicked()
            {
                self.toggle_loop()
            }
            if old != (self.a, self.b) && self.repeat {
                self.repeat = false;
                self.toggle_loop()
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("{}   /   {}", time(self.clock.t), time(s.duration)))
                        .color(WHITE)
                        .size(16.),
                );
                ui.label(RichText::new(format!("Bar {bar}")).color(GOLD));
            });
        });
        if old_speed != self.speed && self.playing {
            self.play(self.clock.remaining > 0.)
        }
        let (r, res) =
            ui.allocate_exact_size(vec2(ui.available_width(), 24.), Sense::click_and_drag());
        let x = |t: f64| r.left() + r.width() * (t / s.duration) as f32;
        let p = ui.painter();
        let y = r.center().y;
        p.rect_filled(
            Rect::from_min_max(pos2(r.left(), y - 3.), pos2(r.right(), y + 3.)),
            3.,
            Color32::from_gray(65),
        );
        p.rect_filled(
            Rect::from_min_max(pos2(r.left(), y - 3.), pos2(x(self.clock.t), y + 3.)),
            3.,
            MINT,
        );
        if self.repeat {
            p.rect_filled(
                Rect::from_min_max(
                    pos2(x(s.bar(self.a - 1)), y - 5.),
                    pos2(x(s.bar(self.b)), y + 5.),
                ),
                2.,
                GOLD.gamma_multiply(0.75),
            );
        }
        for (i, _) in &s.sections {
            let u = x(s.bar(*i - 1));
            p.line_segment([pos2(u, y - 6.), pos2(u, y + 6.)], Stroke::new(1.2, GREY));
        }
        p.circle_filled(pos2(x(self.clock.t), y), 6., WHITE);
        self.scrub(&res, false);
        selected
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if let Some(c) = self.audio.poll() {
            match c {
                Ok(c) => {
                    self.clock = c;
                    self.playing = !c.done
                }
                Err(e) => {
                    self.playing = false;
                    self.error = e.to_string();
                    self.clock.remaining = 0.
                }
            }
        }
        if let Some((child, out)) = &mut self.export {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
            match child.try_wait() {
                Ok(None) => {}
                status => {
                    self.message = if status.is_ok_and(|r| r.is_some_and(|s| s.success())) {
                        format!("Saved {}", out.display())
                    } else {
                        "Export failed. Check the terminal for FFmpeg errors.".into()
                    };
                    self.export = None;
                }
            }
        }
        if self.playing {
            ui.ctx().request_repaint();
        }
        self.panel(ui);
    }
}
impl App {
    fn panel(&mut self, ui: &mut Ui) {
        let pressed = |key| {
            ui.input(|i| {
                i.events.iter().any(|event| {
                    matches!(event,
                        Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key
                    )
                })
            })
        };
        let old_mix = self.mix;
        if pressed(Key::F2) && !self.show_shortcuts {
            self.show_mixer = !self.show_mixer;
        } else if self.show_mixer {
            if !ui.ctx().egui_wants_keyboard_input()
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Space))
            {
                self.play_pause(false);
            }
        } else if pressed(Key::F1) {
            self.show_shortcuts = !self.show_shortcuts;
        } else if pressed(Key::Escape) && !self.show_shortcuts && !Popup::is_any_open(ui.ctx()) {
            // A drag can have paused the audio temporarily. Don't resume on release.
            self.resume = false;
            if self.playing {
                self.pause();
            }
        }
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(12))
            .show(ui, |ui| {
                let selected = self.controls(ui);
                if !self.message.is_empty() {
                    ui.horizontal(|ui| {
                        ui.colored_label(MINT, &self.message);
                        if ui.small_button("Dismiss").clicked() {
                            self.message.clear()
                        }
                    });
                }
                if !self.error.is_empty() {
                    ui.colored_label(GOLD, &self.error);
                }
                let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
                let bounds = r.shrink2(vec2(0., r.height() * 0.22));
                let res = ui
                    .interact(bounds, ui.id().with("timeline"), Sense::click_and_drag())
                    .on_hover_and_drag_cursor(if self.grid_drag.is_some() {
                        CursorIcon::Grabbing
                    } else {
                        CursorIcon::Grab
                    });
                self.scrub(&res, true);
                let s = &self.songs[self.index];
                view::draw(
                    ui.painter(),
                    r,
                    s,
                    self.clock,
                    self.zoom,
                    view::CountInMotion::Stationary,
                );
                // Finish the old song's entire frame before switching the transport and view together.
                if selected != self.index {
                    self.pause();
                    self.index = selected;
                    self.grid_drag = None;
                    self.clock = Clock::default();
                    self.repeat = false;
                    self.resume = false;
                    self.a = 1;
                    self.b = self.songs[selected].sections.get(1).map_or(1, |x| x.0 - 1);
                    self.error.clear();
                    ui.ctx().request_repaint();
                }
            });
        if self.show_shortcuts {
            self.shortcut_modal(ui);
        } else if self.show_mixer {
            let modal = Modal::new(Id::new("mixer"))
                .frame(Frame::popup(ui.style()).inner_margin(20))
                .show(ui.ctx(), |ui| self.mix.show(ui, self.playing));
            if modal.inner {
                self.play_pause(false);
            }
            if modal.should_close() {
                self.show_mixer = false;
            }
        }
        if self.mix != old_mix {
            self.audio.set_levels(self.mix.levels());
        }
    }
    fn shortcut_modal(&mut self, ui: &Ui) {
        let modal = Modal::new(Id::new("keyboard_shortcuts"))
            .frame(Frame::popup(ui.style()).inner_margin(20))
            .show(ui.ctx(), |ui| {
                ui.set_width(340.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Keyboard shortcuts").size(20.).color(WHITE));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.button("Close  Esc").clicked() {
                            ui.close();
                        }
                    });
                });
                ui.add_space(10.);
                Grid::new("shortcut_list")
                    .spacing([20., 9.])
                    .show(ui, |ui| {
                        for (keys, action) in [
                            ("Space", "Play or pause"),
                            ("Esc", "Stop playback or count-in"),
                            ("Ctrl + Space", "Play from loop start"),
                            ("L", "Toggle loop"),
                            ("M", "Toggle metronome"),
                            ("C", "Toggle chords-only playback"),
                            ("V", "Toggle vocal melody"),
                            ("←  /  →", "Previous / next bar"),
                            ("Home", "Return to song start"),
                            ("↑  /  ↓", "Speed up / slow down by 5%"),
                            ("F", "Toggle fullscreen"),
                            ("F1", "Show or hide shortcuts"),
                            ("F2", "Show or hide mixer"),
                        ] {
                            Frame::new()
                                .fill(BG)
                                .corner_radius(5)
                                .inner_margin(Margin::symmetric(9, 4))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(keys).color(MINT).strong());
                                });
                            ui.label(RichText::new(action).color(WHITE));
                            ui.end_row();
                        }
                    });
            });
        if modal.should_close() {
            self.show_shortcuts = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn grid_drag_follows_the_pointer_and_keeps_click_seek() {
        let mut app = App::new(library().unwrap());
        let ctx = Context::default();
        view::setup(&ctx);
        let frame = |app: &mut App, x, press: Option<bool>| {
            let pos = pos2(x, 420.);
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1304., 850.))),
                events: vec![Event::PointerMoved(pos)],
                ..Default::default()
            };
            if let Some(pressed) = press {
                input.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                });
            }
            ctx.run_ui(input, |ui| app.panel(ui)).textures_delta.clear();
        };
        let s = app.songs[0].clone();
        app.zoom = 1.5;
        app.seek(s.time(20.));
        frame(&mut app, 700., None);
        frame(&mut app, 700., Some(true));
        frame(&mut app, 586., None);
        assert!((app.clock.t - s.time(21.)).abs() < 1e-5);
        frame(&mut app, 814., None);
        frame(&mut app, 814., Some(false));
        assert!((app.clock.t - s.time(19.)).abs() < 1e-5);
        assert!(!app.playing);
        frame(&mut app, 486., Some(true));
        frame(&mut app, 486., Some(false));
        assert!((app.clock.t - s.time(20.)).abs() < 1e-5);
    }

    #[test]
    fn song_picker_keeps_controls_in_place() {
        let mut songs: Vec<_> = ["songs/honey.json", "songs/weather.json"]
            .map(|path| Arc::new(Song::load(path.as_ref()).unwrap()))
            .into();
        Arc::get_mut(&mut songs[1]).unwrap().artist = "Longer Artist Name".into();
        Arc::get_mut(&mut songs[1]).unwrap().sections[0].1 = "Verse 1 · full band".into();
        let mut app = App::new(songs);
        let ctx = Context::default();
        view::setup(&ctx);
        let mut frame = |events: Vec<Event>| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 850.))),
                    events,
                    ..Default::default()
                },
                |ui| app.panel(ui),
            );
            output.textures_delta.clear();
            let mut labels = std::collections::HashMap::new();
            for item in output.shapes {
                if let Shape::Text(text) = item.shape {
                    labels
                        .entry(text.galley.text().to_owned())
                        .or_insert(text.pos + text.galley.size() * 0.5);
                }
            }
            labels
        };
        let initial = frame(vec![]);
        let pointer = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let picker = initial["Honey I Sure Miss You"];
        frame(pointer(picker, true));
        frame(pointer(picker, false));
        let popup = frame(vec![]);
        let choice = popup["The Weather"];
        frame(pointer(choice, true));
        let changing = frame(pointer(choice, false));
        let after = frame(vec![]);
        assert_eq!(app.index, 1);
        for label in ["Restart", "Loop section", "BAR"] {
            assert_eq!(
                changing.get(label),
                Some(&initial[label]),
                "{label} during switch"
            );
            assert_eq!(
                after.get(label),
                Some(&initial[label]),
                "{label} after switch"
            );
        }
    }
    #[test]
    fn mixer_controls_playback_and_resets_the_mix() {
        let mut app = App::new(library().unwrap());
        app.audio = Audio::disconnected();
        let ctx = Context::default();
        view::setup(&ctx);
        let frame = |app: &mut App, events| {
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 680.))),
                    events,
                    ..Default::default()
                },
                |ui| app.panel(ui),
            );
            output.textures_delta.clear();
            output.shapes
        };
        let key = |key| {
            [true, false]
                .map(|pressed| Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .to_vec()
        };
        frame(&mut app, key(Key::F2));
        assert!(app.show_mixer);
        frame(&mut app, key(Key::Space));
        assert!(app.playing);
        let shapes = frame(&mut app, key(Key::L));
        assert!(!app.repeat);
        let click = |app: &mut App, label: &str| {
            let pos = shapes
                .iter()
                .find_map(|s| match &s.shape {
                    Shape::Text(t) if t.galley.text() == label => {
                        Some(t.visual_bounding_rect().center())
                    }
                    _ => None,
                })
                .unwrap();
            for pressed in [true, false] {
                frame(
                    app,
                    vec![
                        Event::PointerMoved(pos),
                        Event::PointerButton {
                            pos,
                            pressed,
                            button: PointerButton::Primary,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
        };
        click(&mut app, "Synth chords");
        assert!(app.mix.chords.enabled && app.mix.recording.enabled);
        click(&mut app, "Vocal melody");
        assert!(app.mix.melody.enabled);
        click(&mut app, "Reset mix");
        assert!(app.mix == Mixer::default());
        frame(&mut app, key(Key::Escape));
        assert!(app.playing && !app.show_mixer);
    }
    #[test]
    fn shortcut_modal_blocks_player_keys_and_closes_with_escape_or_f1() {
        let mut app = App::new(library().unwrap());
        app.audio = Audio::disconnected();
        app.playing = true;
        let ctx = Context::default();
        view::setup(&ctx);
        let press = |app: &mut App, key| {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 680.))),
                events: [true, false]
                    .map(|pressed| Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    })
                    .into(),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.panel(ui));
            output.textures_delta.clear();
            output.shapes
        };
        press(&mut app, Key::F1);
        assert!(app.show_shortcuts);
        press(&mut app, Key::Space);
        let shapes = press(&mut app, Key::L);
        assert!(app.playing && !app.repeat);
        for label in [
            "Keyboard shortcuts",
            "Ctrl + Space",
            "Show or hide shortcuts",
        ] {
            assert!(shapes.iter().any(|shape| matches!(&shape.shape, Shape::Text(t)
                if t.galley.text() == label && shape.clip_rect.contains_rect(t.visual_bounding_rect()))), "{label}");
        }
        press(&mut app, Key::Escape);
        assert!(!app.show_shortcuts);
        assert!(app.playing);
        press(&mut app, Key::F1);
        assert!(app.show_shortcuts);
        press(&mut app, Key::F1);
        assert!(!app.show_shortcuts);
        app.repeat = true;
        app.clock.t = 1.;
        press(&mut app, Key::Escape);
        assert!(!app.playing && app.repeat);
        assert_eq!(app.clock.t, 1.);
        app.resume = true;
        press(&mut app, Key::Escape);
        assert!(!app.resume && !app.playing);
    }
    #[test]
    fn keyboard_and_seek() {
        let mut app = App::new(library().unwrap());
        let ctx = Context::default();
        view::setup(&ctx);
        let key = |app: &mut App, key| {
            let mut input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1280., 850.))),
                ..Default::default()
            };
            input.events.push(Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            });
            ctx.run_ui(input, |ui| app.panel(ui)).textures_delta.clear();
        };
        assert!(!app.mix.chords_only());
        key(&mut app, Key::C);
        assert!(app.mix.chords_only() && !app.playing);
        key(&mut app, Key::ArrowDown);
        assert_eq!(app.speed, 95);
        key(&mut app, Key::ArrowRight);
        assert_eq!(app.clock.t, app.songs[0].bar(1));
        key(&mut app, Key::L);
        assert!(app.repeat);
        assert_eq!(app.clock.t, 0.);
        app.audio = Audio::disconnected();
        app.play(true);
        assert!(app.clock.remaining > 0.);
        assert!(!app.mix.melody.enabled);
        key(&mut app, Key::V);
        assert!(app.mix.melody.enabled && app.mix.chords_only() && app.playing);
        assert!(!app.mix.metronome.enabled);
        let remaining = app.clock.remaining;
        key(&mut app, Key::M);
        assert!(app.mix.metronome.enabled && app.playing && app.mix.count.enabled);
        assert_eq!(app.clock.remaining, remaining);
        key(&mut app, Key::Escape);
        assert!(!app.playing);
        assert_eq!(app.clock.remaining, 0.);
        app.seek(19.);
        assert!(app.repeat);
        key(&mut app, Key::L);
        assert!(!app.repeat);
        let s = &app.songs[0];
        assert!((view::time_at(s, 19., 360. / 1280., 1.) - 19.).abs() < 1e-6);
    }
    #[test]
    fn seeking_preserves_loop_and_only_repeats_if_end_is_ahead() {
        let mut app = App::new(library().unwrap());
        app.audio = Audio::disconnected();
        app.a = 3;
        app.b = 6;
        app.toggle_loop();
        let s = app.songs[0].clone();
        let range = Some((s.bar(2), s.bar(6)));
        app.seek(s.bar(1));
        app.play(false);
        for (bar, expected) in [(1, range), (6, None), (7, None), (4, range), (0, range)] {
            if bar != 1 {
                app.seek(s.bar(bar));
            }
            assert!(app.repeat);
            assert_eq!(app.clock.t, s.bar(bar));
            assert_eq!(app.playback_loop(app.clock.t), expected);
        }
    }
    #[test]
    fn ctrl_space_restarts_active_loop() {
        let mut app = App::new(library().unwrap());
        let ctx = Context::default();
        view::setup(&ctx);
        app.audio = Audio::disconnected();
        app.a = 3;
        app.b = 6;
        app.repeat = true;
        let start = app.songs[0].bar(2);
        for count in [true, false] {
            app.mix.count.enabled = count;
            app.seek(app.songs[0].bar(7));
            let input = RawInput {
                events: vec![Event::Key {
                    key: Key::Space,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::CTRL,
                }],
                ..Default::default()
            };
            ctx.run_ui(input, |ui| app.panel(ui)).textures_delta.clear();
            assert!(app.playing && app.repeat);
            assert_eq!(app.clock.t, start);
            assert_eq!(app.clock.remaining > 0., count);
        }
        app.pause();
    }
    #[test]
    fn refrain_cues() {
        let song = Song::load("songs/honey.json".as_ref()).unwrap();
        for t in [71.45, 144.80, 190.55] {
            let l = song
                .lyrics
                .iter()
                .find(|l| l.times[0] <= t && *l.times.last().unwrap() > t)
                .unwrap();
            assert_eq!(l.words[l.times.partition_point(|&x| x <= t) - 1], "you’re");
        }
    }
}
