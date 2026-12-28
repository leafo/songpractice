// Finds the charts to open, and shows what is wrong when there are none. Most people
// start the app from a launcher, where they can't see messages in a terminal.
use crate::{
    App,
    settings::Store,
    timing::Timing,
    view::{BG, GOLD, GREY, MINT, WHITE},
};
use egui::*;
use std::{
    fmt,
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq)]
pub enum Problem {
    Missing(PathBuf),
    Empty(PathBuf),
    NoCharts(PathBuf),
    Unreadable(PathBuf, String),
    // The name of each chart and what is wrong with it.
    Invalid(PathBuf, Vec<(String, String)>),
}

impl Problem {
    fn title(&self) -> &'static str {
        match self {
            Self::Invalid(..) => "No songs could be opened",
            _ => "No songs found",
        }
    }

    fn dir(&self) -> &Path {
        match self {
            Self::Missing(dir)
            | Self::Empty(dir)
            | Self::NoCharts(dir)
            | Self::Unreadable(dir, _)
            | Self::Invalid(dir, _) => dir,
        }
    }

    fn summary(&self) -> String {
        let dir = self.dir().display();
        match self {
            Self::Missing(_) => {
                format!("{dir} doesn't exist. Create it and copy your charts and recordings there.")
            }
            Self::Empty(_) => format!("{dir} is empty. Copy your charts and recordings there."),
            Self::NoCharts(_) => format!(
                "{dir} has no charts. Each song needs a .json chart as well as its recording."
            ),
            Self::Unreadable(_, reason) => format!("{dir} can't be read: {reason}"),
            Self::Invalid(..) => format!("Every chart in {dir} has a problem."),
        }
    }
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}. {}", self.title(), self.summary())?;
        if let Self::Invalid(_, charts) = self {
            for (name, reason) in charts {
                write!(f, "\n{name}: {reason}")?;
            }
        }
        Ok(())
    }
}
impl std::error::Error for Problem {}

pub fn chart_paths(dir: &Path) -> Result<Vec<PathBuf>, Problem> {
    let read = || -> std::io::Result<Vec<_>> {
        std::fs::read_dir(dir)?
            .map(|entry| entry.map(|e| e.path()))
            .collect()
    };
    let mut paths = read().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => Problem::Missing(dir.into()),
        _ => Problem::Unreadable(dir.into(), e.to_string()),
    })?;
    let hidden = |path: &PathBuf| {
        path.file_name()
            .is_some_and(|n| n.as_encoded_bytes()[0] == b'.')
    };
    if paths.iter().all(hidden) {
        return Err(Problem::Empty(dir.into()));
    }
    paths.retain(|p| p.extension().is_some_and(|x| x == "json"));
    if paths.is_empty() {
        return Err(Problem::NoCharts(dir.into()));
    }
    paths.sort();
    Ok(paths)
}

pub enum Library {
    // The folder that holds `songs`, and `sample_songs` in the source repository.
    Default(PathBuf),
    Directory(PathBuf),
}

impl Library {
    // The working directory if it has songs, then the source repository, then home.
    pub fn default_location() -> Self {
        let source = Path::new(env!("CARGO_MANIFEST_DIR"));
        let here = std::env::current_dir().unwrap_or_default();
        let root = if here.join("songs").is_dir() || here.join("sample_songs").is_dir() {
            here
        } else if source.is_dir() {
            source.into()
        } else {
            std::env::var_os("HOME").map_or(here, PathBuf::from)
        };
        Self::Default(root)
    }

    pub fn open(&self) -> Result<App, Problem> {
        match self {
            Self::Default(root) => App::from_default_library(root),
            Self::Directory(dir) => App::from_dir(dir),
        }
    }
}

enum State {
    Ready(Box<App>),
    // Whether the person has checked again since the window opened.
    Problem(Problem, bool),
}

// The whole window: the player, or the problem that keeps it from opening.
pub struct Window {
    library: Library,
    timing: bool,
    state: State,
}

impl Window {
    pub fn new(ctx: &Context, library: Library, timing: bool) -> Self {
        let mut window = Self {
            library,
            timing,
            state: State::Problem(Problem::Missing(PathBuf::new()), false),
        };
        window.open(ctx, false);
        window
    }

    fn open(&mut self, ctx: &Context, checked: bool) {
        self.state = match self.library.open() {
            Ok(mut app) => {
                app.settings = Store::load();
                app.timing = self.timing.then(Timing::default);
                if let Some(timing) = &app.timing {
                    timing.watch(ctx);
                }
                State::Ready(Box::new(app))
            }
            Err(problem) => {
                eprintln!("{problem}");
                State::Problem(problem, checked)
            }
        };
    }
}

impl Window {
    // `work` is the time the previous frame took, in seconds, without waiting for the screen.
    pub fn show(&mut self, ui: &mut Ui, work: Option<f32>) {
        match &mut self.state {
            State::Ready(app) => app.show(ui, work),
            State::Problem(problem, checked) => {
                if show(ui, problem, *checked) {
                    self.open(ui.ctx(), true);
                    ui.ctx().request_repaint();
                }
            }
        }
    }

    #[cfg(feature = "sdl-host")]
    pub fn app(&mut self) -> Option<&mut App> {
        match &mut self.state {
            State::Ready(app) => Some(app),
            State::Problem(..) => None,
        }
    }

    #[cfg(feature = "sdl-host")]
    pub fn check_again(&mut self, ctx: &Context) {
        if let State::Problem(..) = self.state {
            self.open(ctx, true);
        }
    }

    pub fn close(&mut self) {
        if let State::Ready(app) = &mut self.state {
            app.finish_timing();
        }
    }
}

#[cfg(feature = "eframe-host")]
impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        self.show(ui, frame.info().cpu_usage);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.close();
    }
}

// Whether `dir` can be seen in the ChromeOS Files app, which shows the home folder.
fn in_chromebook_files(dir: &Path) -> bool {
    Path::new("/opt/google/cros-containers").is_dir()
        && std::env::var_os("HOME").is_some_and(|home| dir.starts_with(home))
}

// Returns true when the person asks to check again.
fn show(ui: &mut Ui, problem: &Problem, checked: bool) -> bool {
    let line = |ui: &mut Ui, text: &str, size: f32, color: Color32| {
        ui.add(Label::new(RichText::new(text).size(size).color(color)).wrap());
    };
    CentralPanel::default()
        .frame(Frame::new().fill(BG).inner_margin(24))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.set_max_width(760.);
                ui.add_space(ui.available_height() * 0.16);
                line(ui, problem.title(), 34., WHITE);
                ui.add_space(12.);
                line(ui, &problem.summary(), 18., GREY);
                if in_chromebook_files(problem.dir()) {
                    ui.add_space(8.);
                    let text = "In the Chromebook's Files app, look under Linux files.";
                    line(ui, text, 18., GREY);
                }
                if let Problem::Invalid(_, charts) = problem {
                    ui.add_space(20.);
                    ScrollArea::vertical()
                        .max_height(ui.available_height() - 130.)
                        .show(ui, |ui| {
                            for (name, reason) in charts {
                                line(ui, name, 16., WHITE);
                                line(ui, reason, 15., GOLD);
                                ui.add_space(10.);
                            }
                        });
                }
                ui.add_space(24.);
                let button = Button::new(RichText::new("Check again").size(18.).color(BG));
                let clicked = ui.add_sized([180., 44.], button.fill(MINT)).clicked();
                if checked {
                    ui.add_space(12.);
                    line(
                        ui,
                        "Checked again. There are still no songs to open.",
                        16.,
                        GOLD,
                    );
                }
                clicked
            })
            .inner
        })
        .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const SAMPLE: &str = "sample_songs/old-dan-tucker.json";

    fn texts(ctx: &Context, problem: &Problem, events: Vec<Event>) -> (Vec<(String, Rect)>, bool) {
        let mut clicked = false;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 680.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| clicked |= show(ui, problem, true));
        output.textures_delta.clear();
        let texts = output.shapes.into_iter().filter_map(|s| match s.shape {
            Shape::Text(t) => Some((t.galley.text().to_owned(), t.visual_bounding_rect())),
            _ => None,
        });
        (texts.collect(), clicked)
    }

    #[test]
    fn each_problem_is_named_until_a_chart_opens() {
        let root =
            std::env::temp_dir().join(format!("songpractice-library-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let songs = root.join("songs");
        let library = Library::Default(root.clone());
        let problem = || library.open().err().unwrap();
        assert_eq!(problem(), Problem::Missing(songs.clone()));
        fs::create_dir(&songs).unwrap();
        fs::write(songs.join(".hidden"), "").unwrap();
        assert_eq!(problem(), Problem::Empty(songs.clone()));
        fs::write(songs.join("song.mp3"), "").unwrap();
        assert_eq!(problem(), Problem::NoCharts(songs.clone()));
        fs::write(songs.join("bad.json"), "{").unwrap();
        let invalid = problem();
        let Problem::Invalid(_, charts) = &invalid else {
            panic!("{invalid}")
        };
        assert_eq!(charts[0].0, "bad.json");
        fs::copy(SAMPLE, songs.join("good.json")).unwrap();
        assert_eq!(library.open().ok().unwrap().songs.len(), 1);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn problem_screen_fits_and_can_check_again() {
        let ctx = Context::default();
        crate::view::setup(&ctx);
        let charts = (0..40).map(|i| (format!("{i}.json"), "Missing title or key".into()));
        for problem in [
            Problem::Missing("/home/someone/songs".into()),
            Problem::Invalid("/home/someone/songs".into(), charts.collect()),
        ] {
            texts(&ctx, &problem, vec![]);
            let (shown, _) = texts(&ctx, &problem, vec![]);
            let find = |text: &str| shown.iter().find(|(t, _)| t.contains(text)).unwrap().1;
            assert!(find("/home/someone/songs").width() < 760.);
            assert!(find("Checked again").bottom() < 680.);
            let pos = find("Check again").center();
            let press = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            texts(&ctx, &problem, vec![Event::PointerMoved(pos), press(true)]);
            assert!(texts(&ctx, &problem, vec![press(false)]).1);
        }
    }
}
