// Frame timings for --timing. They stay in memory during playback, because
// printing could itself delay a frame.
use crate::{audio::Clock, time};
use egui::{Context, FullOutput, Plugin, Vec2};
use std::{
    fmt::Write,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Instant,
};

const LISTED: usize = 25;
const UNEVEN_MS: f64 = 4.;

// All times are in milliseconds, except for the position in the song.
struct Frame {
    song: f64,
    // From the start of this frame to the start of the next.
    interval: f64,
    // Preparing and drawing the frame, without waiting for the screen.
    work: f64,
    // The part of the work spent in this app's own code.
    ui: f64,
    // How far the screen moved. None when it returned to the start of a loop.
    step: Option<f64>,
    // How far the audio was ahead of the screen.
    lead: f64,
    // Pixels sent to the GPU for text that was not already in the font texture.
    text: usize,
}
struct Open {
    start: Instant,
    song: f64,
    position: f64,
    lead: f64,
    ui: f64,
}

#[derive(Default)]
pub struct Timing {
    uploads: Arc<AtomicUsize>,
    frames: Vec<Frame>,
    open: Option<Open>,
    window: Vec2,
}

struct Uploads(Arc<AtomicUsize>);
impl Plugin for Uploads {
    fn debug_name(&self) -> &'static str {
        "timing"
    }
    fn output_hook(&mut self, _: &Context, output: &mut FullOutput) {
        let pixels = output
            .textures_delta
            .set
            .values()
            .flatten()
            .map(|delta| delta.image.width() * delta.image.height())
            .sum();
        self.0.fetch_add(pixels, Ordering::Relaxed);
    }
}

impl Timing {
    pub fn watch(&self, ctx: &Context) {
        ctx.add_plugin(Uploads(self.uploads.clone()));
    }

    // Leaves out the wait between a play command and the first sound.
    pub fn restart(&mut self) {
        self.open = None;
    }

    // `work` is the time the previous frame took without waiting for the screen, in seconds.
    pub fn begin_frame(
        &mut self,
        ctx: &Context,
        clock: Clock,
        speed: f64,
        audio_lead: f64,
        work: Option<f32>,
    ) {
        let now = Instant::now();
        let position = (clock.t - clock.remaining) / speed * 1000.;
        let text = self.uploads.swap(0, Ordering::Relaxed);
        if let Some(open) = self.open.take() {
            let step = position - open.position;
            self.frames.push(Frame {
                song: open.song,
                interval: (now - open.start).as_secs_f64() * 1000.,
                work: work.unwrap_or_default() as f64 * 1000.,
                ui: open.ui,
                step: (step >= 0.).then_some(step),
                lead: open.lead,
                text,
            });
        }
        self.window = ctx.content_rect().size() * ctx.pixels_per_point();
        self.open = Some(Open {
            start: now,
            song: clock.t,
            position,
            lead: audio_lead / speed * 1000.,
            ui: 0.,
        });
    }

    pub fn end_ui(&mut self) {
        if let Some(open) = &mut self.open {
            open.ui = open.start.elapsed().as_secs_f64() * 1000.;
        }
    }

    pub fn finish(&mut self, title: &str, speed: usize) {
        self.restart();
        let frames = std::mem::take(&mut self.frames);
        // Skip the short plays that come from seeking.
        if frames.len() >= 60 {
            eprintln!("{}", report(&frames, title, speed, self.window));
        }
    }
}

fn report(frames: &[Frame], title: &str, speed: usize, window: Vec2) -> String {
    let spread = |value: fn(&Frame) -> f64| {
        let mut values: Vec<_> = frames.iter().map(value).collect();
        values.sort_by(f64::total_cmp);
        let at = |fraction: f64| values[((values.len() - 1) as f64 * fraction).round() as usize];
        (at(0.5), at(0.99), at(1.))
    };
    let interval = spread(|f| f.interval);
    // The loop's return has no step to compare, so it counts as even.
    let step = spread(|f| f.step.unwrap_or_default());
    let unevenness = |f: &Frame| f.step.map_or(0., |s| (s - step.0).abs());
    let late = |f: &Frame| f.interval > interval.0 * 1.5;
    let uneven = |f: &Frame| unevenness(f) > UNEVEN_MS;
    let count = |test: &dyn Fn(&Frame) -> bool| frames.iter().filter(|f| test(f)).count();
    let seconds = frames.iter().map(|f| f.interval).sum::<f64>() / 1000.;

    let mut out = format!(
        "\nTiming for {title} at {speed}%, window {:.0}x{:.0} pixels\n\
         {} frames in {seconds:.1} s, {:.1} fps\n\n\
         ms          median     99%     max\n",
        window.x,
        window.y,
        frames.len(),
        frames.len() as f64 / seconds,
    );
    for (name, (median, high, max)) in [
        ("interval", interval),
        ("work", spread(|f| f.work)),
        ("ui", spread(|f| f.ui)),
        ("step", step),
        ("lead", spread(|f| f.lead)),
    ] {
        writeln!(out, "{name:<9} {median:>8.1}{high:>8.1}{max:>8.1}").unwrap();
    }
    writeln!(
        out,
        "\nLate frames: {} ({} with new text). Steps uneven by over {UNEVEN_MS} ms: {}. \
         Frames with new text: {}.",
        count(&late),
        count(&|f| late(f) && f.text > 0),
        count(&uneven),
        count(&|f| f.text > 0),
    )
    .unwrap();

    let mut listed: Vec<_> = frames.iter().filter(|f| late(f) || uneven(f)).collect();
    if listed.is_empty() {
        return out;
    }
    let severity = |f: &Frame| (f.interval - interval.0).max(unevenness(f));
    listed.sort_by(|a, b| severity(b).total_cmp(&severity(a)));
    listed.truncate(LISTED);
    listed.sort_by(|a, b| a.song.total_cmp(&b.song));
    writeln!(
        out,
        "\nWorst frames\n   song  interval    work      ui    step    lead  text pixels"
    )
    .unwrap();
    for f in listed {
        let step = f.step.map_or("loop".into(), |step| format!("{step:.1}"));
        writeln!(
            out,
            "{:>7}{:>10.1}{:>8.1}{:>8.1}{step:>8}{:>8.1}{:>13}",
            time(f.song),
            f.interval,
            f.work,
            f.ui,
            f.lead,
            f.text
        )
        .unwrap();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_lists_late_frames_and_uneven_steps() {
        let mut frames: Vec<_> = (0..100)
            .map(|i| Frame {
                song: i as f64 / 60.,
                interval: 16.,
                work: 4.,
                ui: 1.,
                step: Some(16.),
                lead: 0.,
                text: 0,
            })
            .collect();
        frames[50].interval = 48.;
        frames[50].step = Some(48.);
        frames[50].text = 900;
        frames[70].step = Some(40.);
        frames[90].step = None;
        let text = report(&frames, "Test", 100, Vec2::new(1280., 850.));
        assert!(text.contains(
            "Late frames: 1 (1 with new text). Steps uneven by over 4 ms: 2. \
             Frames with new text: 1."
        ));
        let rows = text.split("text pixels\n").nth(1).unwrap();
        assert_eq!(rows.lines().count(), 2);
    }
}
