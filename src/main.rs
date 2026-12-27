mod audio;
mod calibration;
mod export;
mod guitar;
mod mixer;
mod playhead;
mod settings;
mod sheet;
mod song;
mod synth;
mod timing;
mod toolbar;
mod view;
use anyhow::{Context as _, Result, ensure};
use audio::{Audio, Clock, Play};
use eframe::egui::*;
use mixer::Mixer;
use song::Song;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Instant,
};
use toolbar::{AIDS_MENU, MapDrag, SHORTCUTS_MENU, SOUND_MENU, toggle_fullscreen};
use view::BG;

fn check_song(path: &Path) -> Result<()> {
    let song = Song::load(path)?;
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
        song.notes.len() + song.instrumental_notes().count()
    );
    Ok(())
}
fn main() -> Result<()> {
    let mut args = std::env::args().collect::<Vec<_>>();
    let timing = args.iter().position(|a| a == "--timing");
    if let Some(i) = timing {
        args.remove(i);
    }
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
    if args.len() > 1 && args[1] != "--library" {
        ensure!(
            matches!(args[1].as_str(), "--export" | "--snapshot") && (4..=5).contains(&args.len()),
            "Usage: songpractice [--timing] [--library DIR | --check SONG.json … | --export SONG.json OUTPUT.mp4 [length] | --snapshot SONG.json OUTPUT.png [position]]"
        );
        return export::render(
            Arc::new(Song::load(args[2].as_ref()).with_context(|| args[2].clone())?),
            args[3].as_ref(),
            args.get(4).map(|a| a.parse()).transpose()?,
            args[1] == "--snapshot",
        );
    }
    let mut app = if args.len() > 1 {
        ensure!(
            args.len() == 3,
            "Usage: songpractice [--timing] --library DIR"
        );
        App::from_dir(Path::new(&args[2]))?
    } else {
        let root = if Path::new("songs").is_dir() || Path::new("sample_songs").is_dir() {
            Path::new(".")
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR"))
        };
        App::from_default_library(root)?
    };
    app.settings = settings::Store::load();
    app.timing = timing.map(|_| timing::Timing::default());
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            // Matches the window to assets/songpractice.desktop.
            .with_app_id("songpractice")
            // Rendered from assets/icon.svg.
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!(
                "../assets/icon.png"
            ))?)
            .with_inner_size([1280., 850.])
            .with_min_inner_size([960., 680.]),
        ..Default::default()
    };
    eframe::run_native(
        "Song Practice",
        options,
        Box::new(move |cc| {
            view::setup(&cc.egui_ctx);
            if let Some(timing) = &app.timing {
                timing.watch(&cc.egui_ctx);
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
fn time(t: f64) -> String {
    format!("{}:{:02}", t as u32 / 60, t as u32 % 60)
}
fn export_name(path: &std::path::Path) -> String {
    format!("exports/{}", path.file_name().unwrap().to_string_lossy())
}
struct App {
    songs: Vec<Arc<Song>>,
    index: usize,
    guitars: Vec<guitar::Guitar>,
    audio: Audio,
    clock: Clock,
    playhead: playhead::Playhead,
    frame_start: Instant,
    playing: bool,
    performing: bool,
    sheet: sheet::Sheet,
    mix: Mixer,
    aids: view::PracticeAids,
    // Shift+Space can start a count-in while the count-in setting is off.
    extra_count: bool,
    speed: usize,
    zoom: f32,
    repeat: bool,
    a: usize,
    b: usize,
    error: String,
    resume: bool,
    grid_drag: Option<(f64, f32)>,
    map_drag: Option<MapDrag>,
    export: Option<export::Job>,
    message: String,
    timing: Option<timing::Timing>,
    settings: settings::Store,
    calibration: Option<calibration::Calibration>,
}
impl App {
    fn from_default_library(root: &Path) -> Result<Self> {
        let personal = root.join("songs");
        if personal.try_exists()? {
            let paths = Self::chart_paths(&personal)?;
            if !paths.is_empty() {
                return Self::from_paths(paths);
            }
        }
        Self::from_dir(&root.join("sample_songs"))
    }

    fn from_dir(dir: &Path) -> Result<Self> {
        let paths = Self::chart_paths(dir)?;
        ensure!(
            !paths.is_empty(),
            "No song files found in {}",
            dir.display()
        );
        Self::from_paths(paths)
    }

    fn chart_paths(dir: &Path) -> Result<Vec<PathBuf>> {
        let mut paths = std::fs::read_dir(dir)
            .with_context(|| dir.display().to_string())?
            .map(|entry| entry.map(|e| e.path()))
            .collect::<std::io::Result<Vec<_>>>()?;
        paths.retain(|p| p.extension().is_some_and(|x| x == "json"));
        paths.sort();
        Ok(paths)
    }

    fn from_paths(paths: Vec<PathBuf>) -> Result<Self> {
        let mut songs = Vec::new();
        let mut errors = Vec::new();
        for path in paths {
            match Song::load(&path) {
                Ok(song) => songs.push(Arc::new(song)),
                Err(err) => errors.push(format!("{}: {err:#}", path.display())),
            }
        }
        ensure!(
            !songs.is_empty(),
            "No valid songs found\n{}",
            errors.join("\n")
        );
        let mut app = Self::new(songs);
        if let Some(first) = errors.first() {
            eprintln!("Skipped invalid songs\n{}", errors.join("\n"));
            app.error = format!("Skipped {first}");
            if errors.len() > 1 {
                app.error
                    .push_str(&format!(" (+{} more)", errors.len() - 1));
            }
        }
        Ok(app)
    }

    fn new(songs: Vec<Arc<Song>>) -> Self {
        let b = songs[0].sections.get(1).map_or(1, |e| e.0 - 1);
        Self {
            guitars: songs
                .iter()
                .map(|s| guitar::Guitar::new(s, s.capo, 0))
                .collect(),
            songs,
            index: 0,
            audio: Audio::new(),
            clock: Clock::default(),
            playhead: playhead::Playhead::default(),
            frame_start: Instant::now(),
            playing: false,
            performing: false,
            sheet: sheet::Sheet::default(),
            mix: Mixer::default(),
            aids: view::PracticeAids::default(),
            extra_count: false,
            speed: 100,
            zoom: 1.,
            repeat: false,
            a: 1,
            b,
            error: String::new(),
            resume: false,
            grid_drag: None,
            map_drag: None,
            export: None,
            message: String::new(),
            timing: None,
            settings: settings::Store::default(),
            calibration: None,
        }
    }
    fn playback_loop(&self, start: f64) -> Option<(f64, f64)> {
        let s = &self.songs[self.index];
        // The first pass may include a lead-in. Past the loop, play through to the end.
        (self.repeat && start < s.bar(self.b)).then(|| (s.bar(self.a - 1), s.bar(self.b)))
    }
    fn levels(&self) -> mixer::Levels {
        let mut mix = self.mix;
        mix.count.enabled |= self.extra_count;
        mix.levels()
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
        self.playhead.stop();
        if let Some(timing) = &mut self.timing {
            timing.restart();
        }
        self.audio.set_levels(self.levels());
        self.audio.set_delay(self.settings.current.audio_delay);
        self.audio.send(Some(Play {
            song: s,
            start,
            count,
            speed: self.speed as f64 / 100.,
            semitones: self.guitars[self.index].semitones,
            repeat: self.playback_loop(start),
        }));
    }
    fn pause(&mut self) {
        self.playing = false;
        self.clock.remaining = 0.;
        self.audio.send(None);
        self.finish_timing();
    }
    fn play_pause(&mut self, ctrl: bool) {
        self.extra_count = false;
        if ctrl && self.repeat {
            self.clock.t = self.songs[self.index].bar(self.a - 1);
            self.play(self.mix.count.enabled)
        } else if self.playing {
            self.pause()
        } else {
            self.play(self.mix.count.enabled)
        }
    }
    fn play_pause_flipped_count(&mut self) {
        if self.playing {
            self.pause()
        } else {
            self.extra_count = !self.mix.count.enabled;
            self.play(self.extra_count)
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
    fn start_loop(&mut self) {
        self.repeat = false;
        self.toggle_loop();
    }
    fn restart_if_playing(&mut self) {
        if self.playing {
            self.play(self.clock.remaining > 0.)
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
        self.export = Some(export::Job::start(
            &song.path,
            output,
            &self.guitars[self.index],
            self.aids,
            self.mix,
        )?);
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
        } else if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Space)) {
            self.play_pause_flipped_count()
        } else if key(Key::Space) {
            self.play_pause(false)
        }
        if key(Key::C) {
            self.mix.toggle_chords_only();
        }
        if key(Key::V) {
            self.mix.melody.enabled = !self.mix.melody.enabled;
        }
        if key(Key::B) {
            self.aids.visual_metronome = !self.aids.visual_metronome;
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
            self.speed = (self.speed - 5).max(40);
            self.restart_if_playing()
        }
        if key(Key::ArrowUp) {
            self.speed = (self.speed + 5).min(125);
            self.restart_if_playing()
        }
        if key(Key::F) {
            toggle_fullscreen(ui.ctx())
        }
    }
}
impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        // egui can run another pass to finish the layout of the same frame.
        if ui.ctx().current_pass_index() == 0 {
            self.advance_clock(ui.ctx(), frame.info().cpu_usage);
        }
        if let Some(job) = &mut self.export {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(300));
            match job.child.try_wait() {
                Ok(None) => {}
                status => {
                    self.message = if status.is_ok_and(|r| r.is_some_and(|s| s.success())) {
                        format!("Saved {}", export_name(&job.output))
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
        if let Some(timing) = &mut self.timing {
            timing.end_ui();
        }
        if !self.playing {
            self.finish_timing();
        }
        // Wait for the end of a drag instead of writing the file in every frame.
        if !ui.input(|i| i.pointer.any_down())
            && let Err(e) = self.settings.save_changes()
        {
            self.error = format!("{e:#}");
        }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.finish_timing();
    }
}
impl App {
    fn advance_clock(&mut self, ctx: &Context, work: Option<f32>) {
        let now = Instant::now();
        let elapsed = (now - self.frame_start).as_secs_f64();
        self.frame_start = now;
        let mut audio = None;
        match self.audio.poll() {
            Some(Ok(c)) if c.done => {
                self.clock = c;
                self.playing = false;
            }
            Some(Ok(c)) => audio = Some(c),
            Some(Err(e)) => {
                self.playing = false;
                self.error = e.to_string();
                self.clock.remaining = 0.;
            }
            None => {}
        }
        if !self.playing {
            return;
        }
        let (speed, duration) = match &self.calibration {
            Some(calibration) => (1., calibration.song.duration),
            None => (self.speed as f64 / 100., self.songs[self.index].duration),
        };
        if let Some(clock) = self.playhead.frame(audio, speed, elapsed) {
            self.clock = clock;
            self.clock.t = clock.t.min(duration);
            if let Some(timing) = &mut self.timing
                && self.calibration.is_none()
            {
                timing.begin_frame(ctx, clock, speed, self.playhead.audio_lead(), work);
            }
        }
    }
    fn start_calibration(&mut self) {
        self.pause();
        let calibration = calibration::Calibration::new(self.clock);
        self.clock = Clock::default();
        self.error.clear();
        self.playhead.stop();
        self.playing = true;
        self.audio.set_levels(calibration.levels());
        self.audio.set_delay(calibration.delay());
        self.audio.send(Some(Play {
            song: calibration.song.clone(),
            start: 0.,
            speed: 1.,
            semitones: 0,
            count: false,
            repeat: Some((0., calibration.song.duration)),
        }));
        self.calibration = Some(calibration);
    }

    fn calibrate(&mut self, ui: &mut Ui, mut calibration: calibration::Calibration) {
        let position = (self.clock.t > 0.).then_some(self.clock.t);
        let action = CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(12))
            .show(ui, |ui| calibration.show(ui, position))
            .inner;
        if action.is_none() && self.playing {
            self.audio.set_levels(calibration.levels());
            self.audio.set_delay(calibration.delay());
            self.calibration = Some(calibration);
            return;
        }
        if let Some(calibration::Action::Save(delay)) = action {
            self.settings.current.audio_delay = delay;
        }
        self.pause();
        self.clock = calibration.resume;
        self.audio.set_levels(self.levels());
        self.audio.set_delay(self.settings.current.audio_delay);
        ui.ctx().request_repaint();
    }

    fn finish_timing(&mut self) {
        if let Some(timing) = &mut self.timing {
            timing.finish(&self.songs[self.index].title, self.speed);
        }
    }
    fn practice_view(&mut self, ui: &mut Ui, menu_open: bool) {
        let (r, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
        let bounds = r.shrink2(vec2(0., r.height() * 0.22));
        let res = ui
            .interact(bounds, ui.id().with("timeline"), Sense::click_and_drag())
            .on_hover_and_drag_cursor(if self.grid_drag.is_some() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        // A click outside an open menu only closes it.
        if !(menu_open && res.clicked()) {
            self.scrub(&res, true);
        }
        let s = &self.songs[self.index];
        view::draw(
            ui.painter(),
            r,
            s,
            self.clock,
            self.zoom,
            view::Display {
                guitar: &self.guitars[self.index],
                motion: view::CountInMotion::Stationary,
                repeat: self.playback_loop(self.clock.t),
                aids: self.aids,
            },
        );
    }
    fn switch_view(&mut self, ctx: &Context) {
        self.pause();
        self.grid_drag = None;
        self.map_drag = None;
        self.resume = false;
        self.performing = !self.performing;
        Popup::close_all(ctx);
        ctx.memory_mut(|m| {
            m.stop_text_input();
            m.move_focus(FocusDirection::None);
        });
        ctx.request_repaint();
    }

    fn panel(&mut self, ui: &mut Ui) {
        if let Some(calibration) = self.calibration.take() {
            return self.calibrate(ui, calibration);
        }
        let pressed = |key| {
            ui.input(|i| {
                i.events.iter().any(|event| {
                    matches!(event,
                        Event::Key { key: k, pressed: true, repeat: false, .. } if *k == key
                    )
                })
            })
        };
        if pressed(Key::Tab) && ui.input(|i| i.modifiers.is_none()) {
            ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
            self.switch_view(ui.ctx());
        }
        let old_mix = self.mix;
        let menu_open = Popup::is_any_open(ui.ctx());
        if !self.performing && pressed(Key::F3) {
            Popup::toggle_id(ui.ctx(), Id::new(AIDS_MENU));
        } else if !self.performing && pressed(Key::F2) {
            Popup::toggle_id(ui.ctx(), Id::new(SOUND_MENU));
        } else if pressed(Key::F1) {
            Popup::toggle_id(ui.ctx(), Id::new(SHORTCUTS_MENU));
        } else if pressed(Key::Escape) && !menu_open {
            // A drag can have paused the audio temporarily. Don't resume on release.
            self.resume = false;
            if self.playing {
                self.pause();
            }
        }
        CentralPanel::default()
            .frame(Frame::new().fill(BG).inner_margin(12))
            .show(ui, |ui| {
                let performing = self.performing;
                let selected = if performing {
                    self.perform_toolbar(ui)
                } else {
                    self.toolbar(ui, menu_open)
                };
                if performing {
                    self.sheet.show(
                        ui,
                        self.index,
                        &self.songs[self.index],
                        &self.guitars[self.index],
                    );
                } else {
                    self.practice_view(ui, menu_open);
                }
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
        self.notices(ui.ctx());
        if self.mix != old_mix {
            self.audio.set_levels(self.levels());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_are_only_used_without_personal_charts() -> Result<()> {
        use std::fs;
        let root =
            std::env::temp_dir().join(format!("songpractice-default-{}", std::process::id()));
        let samples = root.join("sample_songs");
        let personal = root.join("songs");
        fs::create_dir(&root)?;
        fs::create_dir(&samples)?;
        fs::copy(
            "sample_songs/old-dan-tucker.json",
            samples.join("old-dan-tucker.json"),
        )?;
        assert_eq!(
            App::from_default_library(&root)?.songs[0].title,
            "Old Dan Tucker"
        );
        fs::create_dir(&personal)?;
        fs::write(personal.join("pending.json.draft"), "{")?;
        assert_eq!(
            App::from_default_library(&root)?.songs[0].title,
            "Old Dan Tucker"
        );
        fs::write(personal.join("invalid.json"), "{")?;
        assert!(App::from_default_library(&root).is_err());
        fs::copy(
            "sample_songs/old-dan-tucker.json",
            personal.join("old-dan-tucker.json"),
        )?;
        let app = App::from_default_library(&root)?;
        assert_eq!(app.songs.len(), 1);
        assert_eq!(app.songs[0].path.parent(), Some(personal.as_path()));
        fs::remove_dir_all(root)?;
        Ok(())
    }

    #[test]
    fn library_skips_bad_charts_and_reports_failures() -> Result<()> {
        use std::{fs, time::SystemTime};
        let id = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)?
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("songpractice-{id}"));
        fs::create_dir(&dir)?;
        fs::write(dir.join("unfinished.json.draft"), "{")?;
        let error = App::from_dir(&dir).err().unwrap().to_string();
        assert!(error.contains("No song files"));

        fs::write(dir.join("bad.json"), "{")?;
        let original = fs::read("sample_songs/old-dan-tucker.json")?;
        let mut chart: serde_json::Value = serde_json::from_slice(&original)?;
        chart["title"] = " ".into();
        fs::write(dir.join("blank.json"), chart.to_string())?;
        let error = App::from_dir(&dir).err().unwrap().to_string();
        assert!(error.contains("bad.json") && error.contains("blank.json"));
        assert!(error.contains("Missing title or key"));

        fs::write(dir.join("valid.json"), original)?;
        let app = App::from_dir(&dir)?;
        fs::remove_dir_all(dir)?;
        assert_eq!(app.songs.len(), 1);
        assert_eq!(app.songs[0].title, "Old Dan Tucker");
        assert!(app.error.contains("bad.json") && app.error.contains("+1 more"));

        let mut screen = Screen::new(vec2(960., 680.));
        screen.app = app;
        screen.click_label("Dismiss");
        assert!(screen.app.error.is_empty());
        Ok(())
    }

    #[test]
    fn grid_drag_follows_the_pointer_and_keeps_click_seek() {
        let mut app = App::from_dir(Path::new("sample_songs")).unwrap();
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
        let path = Path::new("sample_songs/old-dan-tucker.json");
        let first = Song::load(path).unwrap();
        let mut second = Song::load(path).unwrap();
        second.title = "Alternate take".into();
        second.artist = "Longer Artist Name".into();
        second.sections[0].1 = "Verse 1 · full band".into();
        let mut app = App::new(vec![Arc::new(first), Arc::new(second)]);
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
        let picker = initial["Old Dan Tucker"];
        frame(pointer(picker, true));
        frame(pointer(picker, false));
        let popup = frame(vec![]);
        let choice = popup["Alternate take"];
        frame(pointer(choice, true));
        let changing = frame(pointer(choice, false));
        let after = frame(vec![]);
        assert_eq!(app.index, 1);
        for label in ["Play", "100%", "Recording only", "BAR"] {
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
    fn key_events(key: Key) -> Vec<Event> {
        [true, false]
            .map(|pressed| Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: Modifiers::NONE,
            })
            .to_vec()
    }
    fn pointer_events(pos: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                pressed,
                button: PointerButton::Primary,
                modifiers: Modifiers::NONE,
            },
        ]
    }
    struct Screen {
        app: App,
        ctx: Context,
        size: Vec2,
    }
    impl Screen {
        fn new(size: Vec2) -> Self {
            let mut app = App::from_dir(Path::new("sample_songs")).unwrap();
            app.audio = Audio::disconnected();
            let ctx = Context::default();
            view::setup(&ctx);
            let mut screen = Self { app, ctx, size };
            screen.frame(vec![]);
            screen
        }
        fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
                events,
                ..Default::default()
            };
            let mut output = self.ctx.run_ui(input, |ui| self.app.panel(ui));
            output.textures_delta.clear();
            output
                .shapes
                .into_iter()
                .filter_map(|shape| match shape.shape {
                    Shape::Text(text)
                        if shape.clip_rect.intersects(text.visual_bounding_rect()) =>
                    {
                        Some((text.galley.text().to_owned(), text.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect()
        }
        fn key(&mut self, key: Key) {
            self.frame(key_events(key));
        }
        fn click(&mut self, pos: Pos2) {
            self.frame(pointer_events(pos, true));
            self.frame(pointer_events(pos, false));
        }
        // The last match is the one on top, since menus are painted after the toolbar.
        fn find(&mut self, label: &str) -> Option<Rect> {
            self.frame(vec![]);
            self.frame(vec![])
                .into_iter()
                .rfind(|(text, _)| text == label)
                .map(|(_, rect)| rect)
        }
        fn click_label(&mut self, label: &str) {
            let rect = self
                .find(label)
                .unwrap_or_else(|| panic!("missing {label}"));
            self.click(rect.center());
        }
        fn is_open(&self, menu: &str) -> bool {
            Popup::is_id_open(&self.ctx, Id::new(menu))
        }
    }

    #[test]
    fn long_song_picker_scrolls_and_reopens_at_selection_in_both_views() {
        let mut screen = Screen::new(vec2(960., 680.));
        let songs = (1..=24)
            .map(|i| {
                let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
                song.title = format!("Song {i}");
                Arc::new(song)
            })
            .collect();
        screen.app = App::new(songs);
        screen.app.audio = Audio::disconnected();
        for performing in [false, true] {
            screen.app.performing = performing;
            screen.app.index = 0;
            let picker = screen
                .frame(vec![])
                .into_iter()
                .find(|(label, _)| label == "Song 1")
                .unwrap()
                .1
                .center();
            screen.click(picker);
            let row = screen.find("Song 3").unwrap();
            assert!(screen.find("Song 24").is_none());
            screen.frame(vec![
                Event::PointerMoved(row.center()),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Page,
                    delta: vec2(0., -3.),
                    phase: TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                },
            ]);
            // Let egui finish smoothing the wheel event.
            for _ in 0..12 {
                screen.frame(vec![]);
            }
            let last = screen.find("Song 24").unwrap();
            assert!(last.bottom() < screen.size.y);
            screen.click(last.center());
            assert_eq!(screen.app.index, 23);
            assert!(!screen.is_open("song_menu"));
            screen.frame(vec![]);
            screen.click(picker);
            assert_eq!(screen.find("Song 24"), Some(last));
            screen.key(Key::Escape);
        }
    }

    #[test]
    fn tempo_drag_previews_until_release_and_click_still_opens_presets() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.play(false);
        let start = screen.find("100%").unwrap().center();
        screen.frame(pointer_events(start, true));
        let left = start - vec2(32., 0.);
        screen.frame(vec![Event::PointerMoved(left)]);
        assert!(screen.find("92%").is_some());
        assert_eq!(screen.app.speed, 100);
        let right = start + vec2(12., 0.);
        screen.frame(vec![Event::PointerMoved(right)]);
        assert!(screen.find("103%").is_some());
        assert_eq!(screen.app.speed, 100);
        screen.frame(pointer_events(right, false));
        assert_eq!(screen.app.speed, 103);
        assert!(!screen.is_open("speed_menu"));
        screen.click_label("103%");
        assert!(screen.is_open("speed_menu"));
        screen.click_label("75%");
        assert_eq!(screen.app.speed, 75);
        assert!(screen.app.playing);
    }

    #[test]
    fn loop_cue_uses_the_held_capo_shape_and_respects_hidden_chords() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        screen.app = App::new(vec![Arc::new(song)]);
        screen.app.audio = Audio::disconnected();
        let s = screen.app.songs[0].clone();
        screen.app.guitars[0] = guitar::Guitar::new(&s, 2, 0);
        // Bar 5 holds G from bar 4. Loop before the change to D at bar 8.
        screen.app.a = 5;
        screen.app.b = 7;
        screen.app.repeat = true;
        screen.app.seek(s.bar(6));
        let cue = |screen: &mut Screen| {
            screen
                .frame(vec![])
                .into_iter()
                .any(|(label, rect)| label == "F" && rect.center().y > 650.)
        };
        assert!(cue(&mut screen));
        assert!(screen.find("LOOP TO").is_some());
        screen.app.aids.hide_next_chord = true;
        assert!(!cue(&mut screen));
        assert!(screen.find("LOOP TO").is_none());
        screen.app.aids.hide_next_chord = false;
        screen.app.aids.hide_chords = true;
        assert!(!cue(&mut screen));
        screen.app.aids.hide_chords = false;
        screen.app.seek(s.bar(7));
        assert!(!cue(&mut screen));
        assert!(screen.find("NEXT").is_some());
        screen.app.seek(s.bar(6));
        screen.app.repeat = false;
        assert!(!cue(&mut screen));
    }

    #[test]
    fn active_loop_bar_drag_restarts_only_on_release() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.start_loop();
        screen.app.play(false);
        let label = screen.find("Loop 1–4").unwrap().center();
        screen.click(label + vec2(76., 0.));
        assert!(screen.is_open("loop_menu"));
        let start = screen.find("1").unwrap().center();
        let end = start + vec2(8., 0.);
        screen.frame(pointer_events(start, true));
        screen.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(screen.app.a, 1);
        screen.frame(pointer_events(end, false));
        assert_eq!(screen.app.a, 3);
        assert_eq!(screen.app.clock.t, screen.app.songs[0].bar(2));
    }

    #[test]
    fn zoom_drag_is_live_and_buttons_keep_twenty_percent_steps() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.click(pos2(928., 32.));
        let start = screen.find("100%").unwrap().center();
        let end = start + vec2(32., 0.);
        screen.frame(pointer_events(start, true));
        screen.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(screen.app.zoom, 1.08);
        screen.frame(pointer_events(end, false));
        screen.click(start + vec2(43., 0.));
        assert_eq!(screen.app.zoom, 1.28);
    }

    #[test]
    fn transpose_drag_defers_pitch_change_until_release() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.click(pos2(928., 32.));
        let label = screen.find("Transpose").unwrap();
        let start = screen
            .frame(vec![])
            .into_iter()
            .find(|(name, r)| name == "0" && r.y_range().contains(label.center().y))
            .unwrap()
            .1
            .center();
        let end = start - vec2(12., 0.);
        screen.frame(pointer_events(start, true));
        screen.frame(vec![Event::PointerMoved(end)]);
        assert_eq!(screen.app.guitars[0].semitones, 0);
        screen.frame(pointer_events(end, false));
        assert_eq!(screen.app.guitars[0].semitones, -3);
        assert_eq!(screen.app.guitars[0].capo, 0);
    }

    #[test]
    fn key_picker_changes_pitch_independently_of_capo_in_both_views() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.seek(6.);
        screen.app.play(false);
        let more = pos2(928., 32.);
        screen.click(more);
        screen.click_label("Key   G");
        // The fullscreen shortcut also has an F label below the picker.
        screen.find("F").unwrap();
        let key = screen
            .frame(vec![])
            .into_iter()
            .find(|(text, _)| text == "F")
            .unwrap()
            .1;
        screen.click(key.center());
        assert_eq!(screen.app.guitars[0].semitones, -2);
        assert_eq!(screen.app.guitars[0].capo, 0);
        assert!(screen.app.playing && screen.app.clock.t == 6.);
        screen.key(Key::Tab);
        assert!(
            screen
                .find("Covered by leafo    ·    F major    ·    4/4")
                .is_some()
        );
        screen.click(more);
        screen.click_label("+");
        assert_eq!(screen.app.guitars[0].shape_key, "E");
        assert_eq!(screen.app.guitars[0].sounding_key, "F");
        screen.click_label("Reset to chart");
        assert_eq!(screen.app.guitars[0].semitones, 0);
        assert_eq!(screen.app.guitars[0].capo, 0);
        assert!(!screen.app.playing);
    }

    #[test]
    fn capo_changes_live_and_resets_to_the_chart_default() {
        let mut screen = Screen::new(vec2(960., 680.));
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.capo = 2;
        screen.app = App::new(vec![Arc::new(song)]);
        screen.app.audio = Audio::disconnected();
        screen.app.seek(6.);
        screen.app.play(false);
        assert!(screen.find("Capo 2 · F shapes").is_some());
        assert!(screen.find("F").is_some() && screen.find("C").is_some());
        screen.click(pos2(928., 32.));
        screen.click_label("+");
        assert!(screen.find("Capo 3 · E shapes").is_some());
        assert!(screen.app.playing && screen.app.clock.t == 6.);
        screen.click_label("Reset capo");
        screen.key(Key::Escape);
        screen.app.play(true);
        assert!(screen.find("Start on F").is_some());
        assert_eq!(screen.app.songs[0].key, "G");
    }

    #[test]
    fn visual_metronome_is_opt_in_and_independent_of_sound() {
        let mut screen = Screen::new(vec2(960., 680.));
        let mix = screen.app.mix;
        assert!(!screen.app.aids.visual_metronome);
        screen.key(Key::B);
        assert!(screen.app.aids.visual_metronome);
        screen.key(Key::F3);
        screen.click_label("Visual metronome");
        assert!(!screen.app.aids.visual_metronome);
        assert!(screen.app.mix == mix && !screen.app.playing);
    }

    fn sample_without_instrumentals() -> Song {
        let mut song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        song.instrumentals.clear();
        song
    }

    #[test]
    fn practice_aids_hide_cues_without_changing_playback() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.songs[0] = Arc::new(sample_without_instrumentals());
        screen.app.seek(6.);
        screen.app.play(false);
        let mix = screen.app.mix;
        let bar = screen.find("BAR").unwrap();
        assert!(screen.find("Now").is_some() && screen.find("D4").is_some());
        assert!(screen.find("G").is_some() && screen.find("D").is_some());
        screen.key(Key::F3);
        assert!(screen.is_open(AIDS_MENU));
        screen.click_label("Hide vocal melody and timed lyrics");
        assert!(screen.find("D4").is_none() && screen.find("Now").is_none());
        let karaoke = |screen: &mut Screen| {
            screen
                .frame(vec![])
                .iter()
                .any(|(label, _)| label.contains("Tucker's"))
        };
        assert!(karaoke(&mut screen));
        screen.click_label("Hide all lyrics");
        assert!(!karaoke(&mut screen));
        screen.click_label("Hide next chord");
        assert!(screen.find("G").is_some() && screen.find("NEXT").is_none());
        assert!(screen.find("D").is_none());
        screen.click_label("Hide all chords");
        screen.key(Key::F3);
        assert!(!screen.is_open(AIDS_MENU));
        assert!(screen.find("G").is_none() && screen.find("PLAY").is_none());
        assert_eq!(screen.find("BAR"), Some(bar));
        assert!(screen.app.playing && screen.app.mix == mix);
        screen.app.play(true);
        assert!(screen.find("COUNT-IN").is_some() && screen.find("Start on G").is_none());
    }

    #[test]
    fn instrumental_keeps_karaoke_rows_stable_across_rests() {
        let mut screen = Screen::new(vec2(960., 680.));
        let mut song = sample_without_instrumentals();
        let first = song.lyrics[0].times[0];
        let second = song.lyrics[1].times[0];
        let rest = (song.lyrics[0].end() + second) / 2.;
        let opening = song.lyrics[0].words.join(" ");
        let preview = song.lyrics[2].words.join(" ");
        song.instrumentals.push(song::Instrumental {
            name: "Lead".into(),
            notes: vec![(0., second + 1., 61)],
        });
        screen.app.songs[0] = Arc::new(song);
        screen.app.seek(0.5);
        let title = screen.find("Lead").unwrap();
        assert!(screen.find(&opening).is_none());
        screen.app.seek(first - 1.);
        let caption = screen.find("Lead").unwrap();
        assert!(caption.bottom() < title.top());
        screen.app.seek(rest);
        assert_eq!(screen.find("Lead"), Some(caption));
        let row = screen.find(&preview).unwrap();
        screen.app.seek(second + 0.1);
        assert_eq!(screen.find("Lead"), Some(caption));
        assert_eq!(screen.find(&preview), Some(row));
    }

    #[test]
    fn instrumental_guide_is_independent_during_vocals() {
        let mut screen = Screen::new(vec2(960., 680.));
        let mut song = sample_without_instrumentals();
        let start = song.lyrics[0].times[0];
        let word = song.lyrics[0].words[0].clone();
        song.instrumentals.push(song::Instrumental {
            name: "Lead".into(),
            notes: vec![(start, start + 0.4, 61)],
        });
        screen.app.songs[0] = Arc::new(song);
        screen.app.seek(start + 0.1);
        assert!(screen.find("Lead").is_some());
        let note = screen.find("C#").unwrap();
        let lyric = screen.find(&word).unwrap();
        assert!(note.bottom() < lyric.top());
        screen.key(Key::F2);
        screen.click_label("Instrumental");
        assert!(screen.app.mix.instrumental.enabled && !screen.app.mix.melody.enabled);
        assert!(screen.find("Reset mix").unwrap().bottom() <= screen.size.y);
        screen.click_label("Recording only");
        assert!(!screen.app.mix.instrumental.enabled);
        screen.click_label("Synth only");
        assert!(screen.app.mix.instrumental.enabled);
        screen.click_label("Reset mix");
        assert!(!screen.app.mix.instrumental.enabled);
    }

    #[test]
    fn adjusting_a_muted_slider_enables_only_that_channel() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.key(Key::F2);
        let row = screen.find("Synth chords").unwrap();
        let start = row.left_center() + vec2(210., 0.);
        screen.click(start);
        assert!(screen.app.mix.chords.enabled);
        screen.click(row.center());
        screen.frame(pointer_events(start, true));
        assert!(!screen.app.mix.chords.enabled);
        let end = start - vec2(36., 0.);
        screen.frame(vec![Event::PointerMoved(end)]);
        let levels = screen.app.mix.levels();
        assert!(levels.chords > 0. && levels.chords < 1.);
        assert_eq!(levels.recording, 1.);
        assert_eq!(levels.melody, 0.);
        assert_eq!(levels.metronome, 0.);
        screen.frame(pointer_events(end, false));
        assert!(screen.app.mix.chords.enabled);
    }

    #[test]
    fn sound_menu_changes_the_mix_while_shortcuts_keep_working() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.songs[0] = Arc::new(sample_without_instrumentals());
        screen.key(Key::F2);
        assert!(screen.is_open(SOUND_MENU));
        screen.key(Key::Space);
        assert!(screen.app.playing);
        screen.key(Key::L);
        assert!(screen.app.repeat);
        screen.click_label("Synth chords");
        assert_eq!(screen.app.mix.source_name(false), "Recording + chords");
        screen.click_label("Vocal melody");
        assert_eq!(screen.app.mix.source_name(false), "Custom mix");
        screen.click_label("Synth only");
        assert_eq!(screen.app.mix.source_name(false), "Synth only");
        assert!(!screen.app.mix.instrumental.enabled);
        screen.click_label("Recording only");
        assert_eq!(screen.app.mix.source_name(false), "Recording only");
        screen.key(Key::C);
        assert_eq!(screen.app.mix.source_name(false), "Chords only");
        screen.click_label("Reset mix");
        assert!(screen.app.mix == Mixer::default());
        assert!(screen.is_open(SOUND_MENU));
        screen.key(Key::Escape);
        assert!(screen.app.playing && !screen.is_open(SOUND_MENU));
    }
    #[test]
    fn clicking_the_grid_closes_a_menu_without_seeking() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let grid = pos2(700., 420.);
        screen.key(Key::F2);
        screen.click(grid);
        assert!(!screen.is_open(SOUND_MENU));
        assert_eq!(screen.app.clock.t, 0.);
        screen.click(grid);
        assert!(screen.app.clock.t > 0.);
    }
    #[test]
    fn perform_turns_pages_and_keeps_practice_paused() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.start_loop();
        screen.app.seek(2.);
        screen.app.mix.metronome.enabled = true;
        screen.app.aids.hide_chords = true;
        screen.app.play(false);
        screen.key(Key::Tab);
        assert!(screen.app.performing && !screen.app.playing);
        assert!(screen.find("INTRO").is_some());
        assert!(screen.find("Play").is_none());
        let first = screen.app.sheet.page_label();
        screen.key(Key::Space);
        let second = screen.app.sheet.page_label();
        assert_ne!(first, second);
        assert!(screen.find("INTRO").is_none());
        screen.key(Key::PageUp);
        assert_eq!(screen.app.sheet.page_label(), first);
        screen.key(Key::PageDown);
        assert_eq!(screen.app.sheet.page_label(), second);
        let mut back = key_events(Key::Space);
        for event in &mut back {
            if let Event::Key { modifiers, .. } = event {
                *modifiers = Modifiers::SHIFT;
            }
        }
        screen.frame(back);
        assert_eq!(screen.app.sheet.page_label(), first);
        screen.key(Key::PageDown);
        screen.key(Key::Home);
        assert_eq!(screen.app.sheet.page_label(), first);
        screen.key(Key::F2);
        screen.key(Key::M);
        screen.key(Key::L);
        assert!(!screen.is_open(SOUND_MENU));
        screen.key(Key::Tab);
        assert!(!screen.app.performing && !screen.app.playing);
        assert!(
            screen.app.repeat && screen.app.mix.metronome.enabled && screen.app.aids.hide_chords
        );
        assert_eq!(screen.app.clock.t, 2.);
        screen.key(Key::Space);
        assert!(screen.app.playing);
    }

    #[test]
    fn both_more_menus_switch_views_and_sheet_controls_are_independent() {
        let mut screen = Screen::new(vec2(960., 680.));
        let more = pos2(928., 32.);
        screen.click(more);
        screen.click_label("Perform");
        assert!(screen.app.performing);
        screen.click_label("Auto columns");
        screen.click_label("1 column");
        assert_eq!(screen.app.sheet.columns, 1);
        screen.click_label("Diagrams");
        assert!(!screen.app.sheet.diagrams);
        screen.click_label("+");
        assert_eq!(screen.app.sheet.size, 110);
        assert_eq!(screen.app.speed, 100);
        screen.click(more);
        screen.click_label("+");
        assert_eq!(screen.app.guitars[0].capo, 1);
        screen.click_label("Practice");
        assert!(!screen.app.performing);
        assert!(screen.find("Play").is_some());
    }

    #[test]
    fn shortcuts_open_from_the_keyboard_and_the_more_menu() {
        let mut screen = Screen::new(vec2(960., 680.));
        screen.app.playing = true;
        screen.key(Key::F1);
        let last = screen.find("This list").unwrap();
        assert!(Rect::from_min_size(Pos2::ZERO, screen.size).contains_rect(last));
        screen.key(Key::Escape);
        assert!(!screen.is_open(SHORTCUTS_MENU) && screen.app.playing);
        screen.app.repeat = true;
        screen.app.clock.t = 1.;
        screen.app.resume = true;
        screen.key(Key::Escape);
        assert!(!screen.app.playing && !screen.app.resume && screen.app.repeat);
        assert_eq!(screen.app.clock.t, 1.);

        screen.click(pos2(928., 32.));
        assert!(screen.is_open("more_menu"));
        screen.click_label("Keyboard shortcuts");
        assert!(screen.is_open(SHORTCUTS_MENU));
        assert!(screen.find("This list").is_some());
        screen.key(Key::F1);
        assert!(!screen.is_open(SHORTCUTS_MENU));
    }
    #[test]
    fn section_map_seeks_and_sets_the_loop() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let s = screen.app.songs[0].clone();
        let verse = screen.find("Verse 1").unwrap().center();
        screen.click(verse);
        assert_eq!(screen.app.clock.t, s.bar(4));
        assert!(!screen.app.repeat);

        let mut drag = |from: f32, to: f32| {
            screen.frame(pointer_events(pos2(from, verse.y), true));
            screen.frame(vec![Event::PointerMoved(pos2((from + to) / 2., verse.y))]);
            screen.frame(vec![Event::PointerMoved(pos2(to, verse.y))]);
            screen.frame(pointer_events(pos2(to, verse.y), false));
            (screen.app.a, screen.app.b, screen.app.repeat)
        };
        let width = 1256.;
        let x = |bar: usize| 12. + width * (s.bar(bar) / s.duration) as f32;
        let middle = |bar: usize| (x(bar - 1) + x(bar)) / 2.;
        assert_eq!(drag(middle(3), middle(6)), (3, 6, true));
        assert_eq!(drag(x(6), middle(9)), (3, 9, true));
        assert_eq!(drag(x(2), middle(5)), (5, 9, true));
        assert_eq!(drag(middle(14), middle(11)), (11, 14, true));
        assert_eq!(screen.app.clock.t, s.bar(10));
    }
    #[test]
    fn short_loop_grabs_the_nearest_edge() {
        let mut screen = Screen::new(vec2(960., 680.));
        // Model a long arrangement so a single bar is narrower than a drag handle.
        let mut chart = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        chart.beats_per_bar = 3;
        chart.sections = vec![(1, "Intro".into()), (81, "Ending".into())];
        chart.grid = (0..160 * 3).map(|i| i as f64 * 0.3125).collect();
        chart.duration = 150.;
        let song = Arc::new(chart);
        screen.app.songs = vec![song.clone()];
        let y = screen.find("Ending").unwrap().center().y;
        let x = |bar| 12. + 936. * (song.bar(bar) / song.duration) as f32;
        // Both edges of bar 95 fall within the same seven-pixel grab radius.
        assert!(x(95) - x(94) < 7.);
        for (from, to, expected) in [
            (x(94), (x(90) + x(91)) / 2., (91, 95)),
            (x(95), (x(98) + x(99)) / 2., (95, 99)),
        ] {
            screen.app.a = 95;
            screen.app.b = 95;
            screen.app.start_loop();
            screen.frame(pointer_events(pos2(from, y), true));
            screen.frame(vec![Event::PointerMoved(pos2(to, y))]);
            screen.frame(pointer_events(pos2(to, y), false));
            assert_eq!((screen.app.a, screen.app.b), expected);
        }
    }

    #[test]
    fn right_clicking_a_section_offers_to_loop_it() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let s = screen.app.songs[0].clone();
        let verse = screen.find("Verse 1").unwrap().center();
        let right_button = |pos, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    pressed,
                    button: PointerButton::Secondary,
                    modifiers: Modifiers::NONE,
                },
            ]
        };
        let moved = verse + vec2(300., 3.);
        screen.frame(right_button(verse, true));
        assert!(screen.find("Loop Verse 1").is_some());
        screen.frame(vec![Event::PointerMoved(moved)]);
        screen.frame(right_button(moved, false));
        assert!(screen.find("Loop Verse 1").is_some());

        let grid = pos2(700., 420.);
        screen.frame(right_button(grid, true));
        screen.frame(right_button(grid, false));
        assert!(screen.find("Loop Verse 1").is_none());

        // Clicks elsewhere on the map only close the menu.
        let other = verse + vec2(400., 0.);
        screen.frame(right_button(verse, true));
        screen.frame(right_button(verse, false));
        screen.frame(right_button(other, true));
        screen.frame(right_button(other, false));
        screen.frame(vec![]);
        assert!(!Popup::is_any_open(&screen.ctx));
        screen.frame(right_button(verse, true));
        screen.frame(right_button(verse, false));
        screen.click(other);
        assert!(!Popup::is_any_open(&screen.ctx));
        assert_eq!(screen.app.clock.t, 0.);

        // A quick click can deliver both events in one frame.
        let mut click = right_button(verse, true);
        click.extend(right_button(verse, false));
        screen.frame(click);
        assert_eq!(screen.app.clock.t, 0.);
        assert!(!screen.app.repeat);
        screen.click_label("Loop Verse 1");
        assert_eq!((screen.app.a, screen.app.b), (5, 12));
        assert!(screen.app.repeat);
        assert_eq!(screen.app.clock.t, s.bar(4));
        assert!(screen.find("Loop Verse 1").is_none());
    }
    #[test]
    fn shift_space_flips_the_count_in_for_one_start() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let press = |modifiers| {
            vec![Event::Key {
                key: Key::Space,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            }]
        };
        for enabled in [true, false] {
            screen.app.mix.count.enabled = enabled;
            screen.frame(press(Modifiers::SHIFT));
            assert!(screen.app.playing);
            assert_eq!(screen.app.clock.remaining > 0., !enabled);
            assert!(screen.app.levels().count > 0.);
            assert_eq!(screen.app.mix.count.enabled, enabled);
            screen.frame(press(Modifiers::SHIFT));
            assert!(!screen.app.playing);
            screen.frame(press(Modifiers::NONE));
            assert_eq!(screen.app.clock.remaining > 0., enabled);
            assert_eq!(screen.app.levels().count > 0., enabled);
            screen.frame(press(Modifiers::NONE));
            assert!(!screen.app.playing);
        }
    }
    #[test]
    fn notices_leave_the_music_in_place() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let bar = screen.find("BAR").unwrap();
        screen.app.message = "Saved exports/old-dan-tucker.mp4".into();
        screen.app.error = "No audio device".into();
        assert!(screen.find("Saved exports/old-dan-tucker.mp4").is_some());
        assert_eq!(screen.find("BAR").unwrap(), bar);
        screen.click_label("Dismiss");
        assert!(screen.app.error.is_empty() && !screen.app.message.is_empty());
        screen.click_label("Dismiss");
        assert!(screen.app.message.is_empty());
    }
    #[test]
    fn toolbar_fits_the_smallest_window() {
        for (width, sound) in [(960., "Sound"), (1280., "Recording only")] {
            let mut screen = Screen::new(vec2(width, 680.));
            let play = screen.find("Play").unwrap();
            let sound = screen.find(sound).unwrap();
            assert!((play.center().y - sound.center().y).abs() < 3.);
            screen.click(pos2(width - 32., play.center().y));
            assert!(screen.is_open("more_menu"), "{width}");
        }
    }
    #[test]
    fn keyboard_and_seek() {
        let mut app = App::from_dir(Path::new("sample_songs")).unwrap();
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
        let mut app = App::from_dir(Path::new("sample_songs")).unwrap();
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
        let mut app = App::from_dir(Path::new("sample_songs")).unwrap();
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
    fn repeated_lyric_cues() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        for t in [19.6, 25.8, 56.7, 93.9, 124.9, 143.5] {
            let l = song
                .lyrics
                .iter()
                .find(|l| l.times[0] <= t && *l.times.last().unwrap() > t)
                .unwrap();
            assert_eq!(l.words[l.times.partition_point(|&x| x <= t) - 1], "way");
        }
    }

    #[test]
    fn audio_delay_is_set_from_the_menu() {
        let mut screen = Screen::new(vec2(1280., 850.));
        let more = screen.size.x - 24.;
        screen.click(pos2(more, 32.));
        let label = screen.find("Audio delay").unwrap();
        let value = screen.find("0 ms").unwrap();
        assert!((label.center().y - value.center().y).abs() < 4.);
        let plus = pos2(value.center().x + 43., value.center().y);
        for _ in 0..3 {
            screen.click(plus);
        }
        assert_eq!(screen.app.settings.current.audio_delay, 15);
        assert!(screen.find("15 ms").is_some());
    }

    #[test]
    fn calibration_saves_the_delay_and_returns_to_the_song() {
        let mut screen = Screen::new(vec2(1280., 850.));
        screen.app.clock.t = 20.;
        let open = |screen: &mut Screen| {
            screen.frame(vec![]);
            screen.click(pos2(screen.size.x - 24., 32.));
            let item = screen.find("Calibrate audio delay").unwrap();
            screen.click(item.center());
            assert!(screen.find("1. Tap to the click").is_some());
        };
        open(&mut screen);
        screen.key(Key::Escape);
        assert!(screen.app.calibration.is_none() && !screen.app.playing);
        assert_eq!(screen.app.clock.t, 20.);

        open(&mut screen);
        for (title, offset) in [("2. Tap to the flash", 0.2), ("3. Check the result", 0.05)] {
            for i in 1..=16 {
                screen.app.clock.t = i as f64 * 0.75 + offset;
                // Keys and touches both count as taps.
                if i % 2 == 0 {
                    screen.key(Key::Space);
                } else {
                    screen.click(pos2(200., 600.));
                }
            }
            assert!(screen.find(title).is_some());
        }
        assert!(screen.find("150 ms").is_some());
        let save = screen.find("Save").unwrap();
        screen.click(save.center());
        assert_eq!(screen.app.settings.current.audio_delay, 150);
        assert!(screen.app.calibration.is_none() && !screen.app.playing);
        assert_eq!(screen.app.clock.t, 20.);
    }
}
