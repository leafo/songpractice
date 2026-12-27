use crate::{
    App,
    audio::{self, Clock},
    mixer::{Levels, Mixer},
    song::Song,
    view,
};
use anyhow::{Result, anyhow, ensure};
use eframe::{
    egui::*,
    egui_glow,
    glow::{self, HasContext},
};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
};
const WIDTH: u32 = 1280;
const FPS: u32 = 30;

const MIX_ENV: &str = "SONGPRACTICE_EXPORT_MIX";
const AIDS_ENV: &str = "SONGPRACTICE_EXPORT_AIDS";
const TRANSPOSE_ENV: &str = "SONGPRACTICE_EXPORT_TRANSPOSE";
const CAPO_ENV: &str = "SONGPRACTICE_EXPORT_CAPO";
const PROGRESS_ENV: &str = "SONGPRACTICE_EXPORT_PROGRESS";

#[derive(serde::Serialize, serde::Deserialize)]
struct ExportMix {
    levels: Levels,
    count_in: bool,
}

impl From<Mixer> for ExportMix {
    fn from(mixer: Mixer) -> Self {
        Self {
            levels: mixer.export_levels(),
            count_in: mixer.count.enabled,
        }
    }
}

pub struct Job {
    pub child: Child,
    pub output: PathBuf,
    progress: Arc<AtomicU8>,
}

impl Job {
    pub fn start(
        chart: &Path,
        output: PathBuf,
        guitar: &crate::guitar::Guitar,
        aids: view::PracticeAids,
        mixer: Mixer,
    ) -> Result<Self> {
        let mut child = Command::new(std::env::current_exe()?)
            .arg("--export")
            .arg(chart)
            .arg(&output)
            .env(PROGRESS_ENV, "1")
            .env(MIX_ENV, serde_json::to_string(&ExportMix::from(mixer))?)
            .env(AIDS_ENV, serde_json::to_string(&aids)?)
            .env(CAPO_ENV, guitar.capo.to_string())
            .env(TRANSPOSE_ENV, guitar.semitones.to_string())
            .stdout(Stdio::piped())
            .spawn()?;
        let pipe = child.stdout.take().unwrap();
        let progress = Arc::new(AtomicU8::new(0));
        let latest = progress.clone();
        // Only the reader waits on the renderer. The UI samples the latest value.
        std::thread::spawn(move || {
            for line in BufReader::new(pipe).lines().map_while(Result::ok) {
                if let Ok(percent @ 0..=100) = line.parse::<u8>() {
                    latest.store(percent, Ordering::Relaxed);
                }
            }
        });
        Ok(Self {
            child,
            output,
            progress,
        })
    }

    pub fn percent(&self) -> u8 {
        self.progress.load(Ordering::Relaxed)
    }
}

fn chapters(song: &Song, count: f64, duration: f64, mut writer: impl Write) -> Result<()> {
    writeln!(writer, ";FFMETADATA1")?;
    let mut markers = Vec::new();
    if count > 0. {
        markers.push((0., "Count-in"));
    }
    markers.extend(
        song.sections
            .iter()
            .map(|(bar, name)| (count + song.bar(*bar - 1), name.as_str()))
            .filter(|(t, _)| *t < duration),
    );
    markers.push((duration, ""));
    for pair in markers.windows(2) {
        let (start, title) = pair[0];
        let title = title
            .replace(['\r', '\n'], " ")
            .replace('\\', "\\\\")
            .replace('=', "\\=")
            .replace(';', "\\;")
            .replace('#', "\\#");
        writeln!(
            writer,
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}",
            (start * 1000.).round(),
            (pair[1].0 * 1000.).round(),
            title
        )?;
    }
    Ok(())
}

struct Temp(std::path::PathBuf);
impl Temp {
    fn create(ext: &str) -> Result<(Self, std::fs::File)> {
        let path = std::env::temp_dir().join(format!("songpractice-{}.{ext}", std::process::id()));
        let mut options = std::fs::File::options();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.write(true).create_new(true).open(&path)?;
        Ok((Self(path), file))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn render(song: Arc<Song>, dest: &Path, limit: Option<f64>, preview: bool) -> Result<()> {
    ensure!(!dest.exists(), "File already exists: {}", dest.display());
    let aids = std::env::var(AIDS_ENV)
        .ok()
        .map(|json| serde_json::from_str(&json))
        .transpose()?
        .unwrap_or_default();
    let capo = std::env::var(CAPO_ENV)
        .ok()
        .and_then(|s| s.parse().ok())
        .filter(|&n| n <= crate::guitar::MAX_CAPO)
        .unwrap_or(song.capo);
    let semitones = std::env::var(TRANSPOSE_ENV)
        .ok()
        .and_then(|s| s.parse::<i8>().ok())
        .filter(|n| (-12..=12).contains(n))
        .unwrap_or(0);
    let guitar = crate::guitar::Guitar::new(&song, capo, semitones);
    let height = if preview { 850 } else { 720 };
    let sdl = sdl2::init().map_err(|e| anyhow!(e))?;
    let video = sdl.video().map_err(|e| anyhow!(e))?;
    let attr = video.gl_attr();
    attr.set_context_profile(sdl2::video::GLProfile::Core);
    attr.set_context_version(3, 3);
    let window = video
        .window("Song Practice export", WIDTH, height)
        .opengl()
        .hidden()
        .build()?;
    let _gl_context = window.gl_create_context().map_err(|e| anyhow!(e))?;
    // SDL owns the current context for the lifetime of the painter.
    let gl = Arc::new(unsafe {
        glow::Context::from_loader_function(|s| video.gl_get_proc_address(s).cast())
    });
    let mut painter = egui_glow::Painter::new(gl.clone(), "", None, false)?;
    let ctx = Context::default();
    view::setup(&ctx);
    let mix: ExportMix = std::env::var(MIX_ENV)
        .ok()
        .map(|json| serde_json::from_str(&json))
        .transpose()?
        .unwrap_or_else(|| Mixer::default().into());
    let count = if mix.count_in { song.count(0.) } else { 0. };
    let duration = (song.duration + count).min(limit.unwrap_or(f64::INFINITY));
    ensure!(preview || duration > 0., "Duration must be positive");
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-n",
        "-loglevel",
        "error",
        "-f",
        "rawvideo",
        "-s",
        &format!("{WIDTH}x{height}"),
        "-r",
        &FPS.to_string(),
        "-pix_fmt",
        "rgba",
        "-i",
        "pipe:0",
    ]);
    let (temp, metadata);
    if preview {
        cmd.args(["-frames:v", "1"]);
    } else {
        let f;
        (temp, f) = Temp::create("raw")?;
        audio::export_audio(&song, mix.levels, mix.count_in, semitones, duration, f)?;
        let meta;
        (metadata, meta) = Temp::create("ffmeta")?;
        chapters(&song, count, duration, meta)?;
        cmd.args([
            "-f",
            "f32le",
            "-ar",
            &audio::RATE.to_string(),
            "-ac",
            "2",
            "-i",
        ])
        .arg(&temp.0)
        .args(["-f", "ffmetadata", "-i"])
        .arg(&metadata.0)
        .args([
            "-map_chapters",
            "2",
            "-metadata",
            &format!("title={}", song.title),
            "-metadata",
            &format!("artist={}", song.artist),
        ])
        .args([
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-t",
            &duration.to_string(),
            "-pix_fmt",
            "yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "16",
            "-c:a",
            "aac",
            "-b:a",
            "256k",
            "-movflags",
            "+faststart",
        ]);
    }
    let mut invoke = || -> Result<()> {
        let mut child = cmd
            .args(["-vf", "vflip"])
            .arg(dest)
            .stdin(Stdio::piped())
            .spawn()?;
        let mut pipe = child.stdin.take().unwrap();
        let mut pixels = vec![0; (WIDTH * height * 4) as usize];
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(WIDTH as f32, height as f32));
        let mut app = preview.then(|| App::new(vec![song.clone()]));
        let frames = if preview {
            1
        } else {
            (duration * FPS as f64).ceil() as usize
        };
        let report = !preview && std::env::var_os(PROGRESS_ENV).is_some();
        let mut last_percent = 0;
        for i in 0..frames {
            let t = i as f64 / FPS as f64 - count;
            let clock = Clock {
                t: t.max(0.),
                remaining: (-t).max(0.),
                done: false,
            };
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| {
                    if let Some(a) = app.as_mut() {
                        a.clock.t = limit.unwrap_or(0.).min(song.duration);
                        a.panel(ui)
                    } else {
                        view::draw(
                            ui.painter(),
                            rect,
                            &song,
                            clock,
                            1.,
                            view::Display {
                                guitar: &guitar,
                                motion: view::CountInMotion::Scrolling,
                                repeat: None,
                                aids,
                            },
                        )
                    }
                },
            );
            let shapes = ctx.tessellate(output.shapes, 1.);
            painter.paint_and_update_textures(
                [WIDTH, height],
                1.,
                &shapes,
                &mut output.textures_delta,
            );
            // RGBA rows require exactly width * 4 bytes, with no packing padding.
            unsafe {
                gl.read_pixels(
                    0,
                    0,
                    WIDTH as i32,
                    height as i32,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelPackData::Slice(Some(&mut pixels)),
                )
            };
            if pipe.write_all(&pixels).is_err() {
                break;
            }
            if report {
                let percent = (i + 1) * 100 / frames;
                if percent != last_percent {
                    // Closing the player should not abort a running export.
                    let _ = writeln!(std::io::stdout(), "{percent}");
                    last_percent = percent;
                }
            }
        }
        drop(pipe);
        ensure!(
            child.wait()?.success(),
            "FFmpeg failed to encode the output"
        );
        Ok(())
    };
    let result = invoke();
    painter.destroy();

    result
}
