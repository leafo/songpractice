use crate::{song::Song, synth::Synth};
use anyhow::{Result, anyhow, ensure};
use std::{
    ffi::c_void,
    path::Path,
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
pub const RATE: usize = 44100;
pub fn decode(path: &Path) -> Result<Vec<f32>> {
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "2", "-ar", "44100", "-f", "f32le", "-"])
        .output()?;
    ensure!(
        result.status.success() && !result.stdout.is_empty(),
        "Decode failed: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    Ok(result
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .copied()
        .map(f32::from_le_bytes)
        .collect())
}
type State = *mut c_void;
#[link(name = "rubberband")]
unsafe extern "C" {
    fn rubberband_new(rate: u32, ch: u32, opt: i32, ratio: f64, pitch: f64) -> State;
    fn rubberband_delete(s: State);
    fn rubberband_get_preferred_start_pad(s: State) -> u32;
    fn rubberband_get_start_delay(s: State) -> u32;
    fn rubberband_process(s: State, buf: *const *const f32, n: u32, end: i32);
    fn rubberband_available(s: State) -> i32;
    fn rubberband_retrieve(s: State, buf: *const *mut f32, n: u32) -> u32;
}
// Each processor lives on the audio producer thread. SDL only consumes queued PCM.
struct Stretch {
    s: State,
    pad: usize,
    skip: usize,
}
impl Drop for Stretch {
    fn drop(&mut self) {
        unsafe { rubberband_delete(self.s) }
    }
}
impl Stretch {
    fn new(speed: f64) -> Result<Self> {
        // Realtime, single threaded, stereo together, R3 finer engine.
        unsafe {
            let s = rubberband_new(RATE as u32, 2, 0x30010001, 1. / speed, 1.);
            ensure!(!s.is_null(), "Cannot initialize Rubber Band");
            Ok(Self {
                s,
                pad: rubberband_get_preferred_start_pad(s) as usize,
                skip: rubberband_get_start_delay(s) as usize,
            })
        }
    }
    fn block(&mut self, src: &[f32], cursor: &mut usize, out: &mut Vec<f32>) {
        let mut l = [0f32; 1024];
        let mut r = l;
        // Both planar buffers outlive each synchronous C call. Never request more than their capacity.
        unsafe {
            let available = rubberband_available(self.s);
            if available < 0 {
                out.resize(2048, 0.);
                return;
            }
            if available > 0 {
                let n = rubberband_retrieve(
                    self.s,
                    [l.as_mut_ptr(), r.as_mut_ptr()].as_ptr(),
                    available.min(1024) as u32,
                ) as usize;
                for i in self.skip.min(n)..n {
                    out.extend([l[i], r[i]])
                }
                self.skip = self.skip.saturating_sub(n);
                return;
            }
            let mut n = self.pad.min(1024);
            self.pad -= n;
            if n == 0 {
                n = (src.len() / 2 - *cursor).min(1024);
                for i in 0..n {
                    l[i] = src[2 * (*cursor + i)];
                    r[i] = src[2 * (*cursor + i) + 1]
                }
                *cursor += n;
            }
            rubberband_process(
                self.s,
                [l.as_ptr(), r.as_ptr()].as_ptr(),
                n as u32,
                (*cursor == src.len() / 2) as i32,
            );
        }
    }
}
const CLICK_FRAMES: usize = 4000;

// A negative offset means the click began in the preceding audio block.
fn mix_click(out: &mut [f32], offset: i64, downbeat: bool) {
    let frequency = if downbeat { 1250. } else { 880. };
    let first = (-offset).max(0) as usize;
    let frames = out
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .skip(offset.max(0) as usize);
    for (j, pair) in (first..CLICK_FRAMES).zip(frames) {
        let t = j as f32 / RATE as f32;
        let p = std::f32::consts::TAU * t * frequency;
        let click = 0.5
            * (-75. * t).exp()
            * (p.sin() + 0.32 * (p * 2.31).sin())
            * (1. - (-2500. * t).exp());
        for sample in pair {
            *sample = (*sample + click).clamp(-1., 1.);
        }
    }
}

// Map each chart beat to an output frame relative to this pass through the loop.
fn mix_metronome(song: &Song, start: f64, rate: f64, produced: usize, out: &mut [f32]) {
    let frame = |t: f64| ((t - start) * rate).round() as i64 - produced as i64;
    let first = song
        .grid
        .partition_point(|&t| t < start || frame(t) <= -(CLICK_FRAMES as i64));
    for (i, &beat) in song.grid.iter().enumerate().skip(first) {
        let offset = frame(beat);
        if offset >= (out.len() / 2) as i64 {
            break;
        }
        mix_click(out, offset, i.is_multiple_of(song.beats_per_bar));
    }
}

pub fn clicks(song: &Song, start: f64, speed: f64) -> Vec<f32> {
    let beats = song.beats_per_bar;
    let period = song.count(start) / beats as f64 / speed;
    let lead = song.lead(start) / speed;
    let mut v = vec![0.; 2 * (period * RATE as f64 * beats as f64).round() as usize];
    for i in 0..beats {
        let start = ((lead + i as f64 * period) * RATE as f64).round() as usize;
        mix_click(&mut v, start as i64, i == 0);
    }
    v
}
#[derive(Clone)]
pub struct Play {
    pub song: Arc<Song>,
    pub start: f64,
    pub speed: f64,
    pub count: bool,
    pub chords_only: bool,
    pub repeat: Option<(f64, f64)>,
}
#[derive(Default, Clone, Copy)]
pub struct Clock {
    pub t: f64,
    pub remaining: f64,
    pub done: bool,
}
pub struct Audio {
    metronome: Arc<AtomicBool>,
    tx: mpsc::Sender<(u64, Option<Play>)>,
    rx: mpsc::Receiver<(u64, Result<Clock>)>,
    id: u64,
}
impl Audio {
    #[cfg(test)]
    pub fn disconnected() -> Self {
        Self {
            metronome: Arc::default(),
            tx: mpsc::channel().0,
            rx: mpsc::channel().1,
            id: 0,
        }
    }

    pub fn new() -> Self {
        let (tx, cmd) = mpsc::channel();
        let (status, rx) = mpsc::channel();
        let metronome = Arc::new(AtomicBool::new(false));
        let enabled = metronome.clone();
        std::thread::spawn(move || {
            let mut cached = None;
            let mut next = cmd.recv();
            while let Ok((id, opt)) = next {
                if let Some(play) = opt {
                    match stream(&play, &mut cached, &cmd, &status, id, &enabled) {
                        Ok(Some(msg)) => {
                            next = Ok(msg);
                            continue;
                        }
                        Err(e) => {
                            let _ = status.send((id, Err(e)));
                        }
                        _ => {}
                    }
                }
                next = cmd.recv();
            }
        });
        Self {
            tx,
            rx,
            id: 0,
            metronome,
        }
    }
    pub fn metronome(&self) -> bool {
        self.metronome.load(Ordering::Relaxed)
    }
    pub fn set_metronome(&self, on: bool) {
        self.metronome.store(on, Ordering::Relaxed);
    }
    pub fn send(&mut self, p: Option<Play>) {
        self.id += 1;
        let _ = self.tx.send((self.id, p));
    }
    pub fn poll(&self) -> Option<Result<Clock>> {
        self.rx
            .try_iter()
            .filter(|(id, _)| *id == self.id)
            .map(|(_, c)| c)
            .last()
    }
}
type Msg = (u64, Option<Play>);
fn stream(
    p: &Play,
    cached: &mut Option<(Arc<Song>, Vec<f32>)>,
    cmd: &mpsc::Receiver<Msg>,
    status: &mpsc::Sender<(u64, Result<Clock>)>,
    id: u64,
    metronome: &AtomicBool,
) -> Result<Option<Msg>> {
    let data = if p.chords_only {
        None
    } else {
        if !cached
            .as_ref()
            .is_some_and(|(s, _)| Arc::ptr_eq(s, &p.song))
        {
            *cached = Some((p.song.clone(), decode(&p.song.audio)?));
        }
        Some(&cached.as_ref().unwrap().1)
    };
    let sdl = sdl2::init().map_err(|e| anyhow!(e))?;
    let audio = sdl.audio().map_err(|e| anyhow!(e))?;
    let spec = sdl2::audio::AudioSpecDesired {
        freq: Some(RATE as i32),
        channels: Some(2),
        samples: Some(512),
    };
    let queue = audio
        .open_queue::<f32, _>(None, &spec)
        .map_err(|e| anyhow!(e))?;
    let rate = RATE as f64 / p.speed;
    let end = p.repeat.map_or(p.song.duration, |r| r.1);
    let frames = |t: f64| (t * rate).round() as usize;
    let intro = if p.count {
        clicks(&p.song, p.start, p.speed)
    } else {
        vec![]
    };
    let first = frames(end - p.start);
    let mut sent = 0;
    let mut start = p.start;
    let mut pre = 0;
    let mut out = Vec::with_capacity(2048);
    let mut running = false;
    loop {
        let synth = p.chords_only.then(|| Synth::new(&p.song, start, end, rate));
        let src = if let Some(data) = data {
            let sample = |t: f64| 2 * ((t * RATE as f64).round() as usize).min(data.len() / 2);
            let src = &data[sample(start)..sample(end)];
            ensure!(!src.is_empty(), "Empty playback range");
            src
        } else {
            &[]
        };
        let len = frames(end - start).max(1);
        let mut stretch = if !p.chords_only && p.speed != 1. {
            Some(Stretch::new(p.speed)?)
        } else {
            None
        };
        let mut cursor = 0;
        let mut produced = 0;
        loop {
            match cmd.try_recv() {
                Ok(msg) => return Ok(Some(msg)),
                Err(mpsc::TryRecvError::Disconnected) => return Ok(None),
                _ => {}
            }
            let queued = queue.size() as usize / 8;
            if !running && (queued >= 4096 || produced == len) {
                queue.resume();
                running = true;
            }
            if produced == len && p.repeat.is_some() {
                break;
            }
            if queued > 6144 || produced == len {
                let elapsed = sent - queued;
                let played = elapsed.saturating_sub(intro.len() / 2);
                let done = produced == len && queued == 0;
                let t = if done {
                    end
                } else if let Some((a, b)) = p.repeat
                    && played >= first
                {
                    a + ((played - first) % frames(b - a).max(1)) as f64 / rate
                } else {
                    p.start + played as f64 / rate
                };
                let remaining = (intro.len() / 2).saturating_sub(elapsed) as f64 / rate;
                let _ = status.send((id, Ok(Clock { t, remaining, done })));
                if done {
                    return Ok(None);
                }
                std::thread::sleep(Duration::from_millis(6));
                continue;
            }
            out.clear();
            if pre < intro.len() {
                let z = (pre + 2048).min(intro.len());
                out.extend_from_slice(&intro[pre..z]);
                pre = z;
            } else {
                if let Some(synth) = &synth {
                    out.resize(2 * (len - produced).min(1024), 0.);
                    synth.render(produced, &mut out);
                } else if let Some(st) = &mut stretch {
                    st.block(src, &mut cursor, &mut out)
                } else {
                    let i = (produced * 2).min(src.len());
                    out.extend_from_slice(&src[i..(i + 2048).min(src.len())]);
                    if out.is_empty() {
                        out.resize(2, 0.)
                    }
                }
                out.truncate(2 * (len - produced));
                if p.repeat.is_some() {
                    for (i, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                        let gain = (produced + i).min(len - produced - i).min(128) as f32 / 128.;
                        for v in pair {
                            *v *= gain
                        }
                    }
                }
                if metronome.load(Ordering::Relaxed) {
                    mix_metronome(&p.song, start, rate, produced, &mut out);
                }
                produced += out.len() / 2;
            }
            if !out.is_empty() {
                queue.queue_audio(&out).map_err(|e| anyhow!(e))?;
                sent += out.len() / 2;
            }
        }
        start = p.repeat.unwrap().0;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metronome_tracks_chart_beats_across_blocks_and_restarts() {
        let song = Song::load(Path::new("songs/honey.json")).unwrap();
        let bar = song.beats_per_bar;
        for speed in [0.4, 1., 1.25] {
            let rate = RATE as f64 / speed;
            // First pass starts partway through a beat, repeats start on the downbeat.
            for start in [song.grid[bar - 1] + 0.01, song.grid[bar]] {
                let frame = |beat: usize| ((song.grid[beat] - start) * rate).round() as usize;
                let mut actual = vec![0.1; frame(bar + 2) * 2];
                let mut expected = actual.clone();
                mix_click(&mut expected, frame(bar) as i64, true);
                mix_click(&mut expected, frame(bar + 1) as i64, false);
                for (block, out) in actual.chunks_mut(2048).enumerate() {
                    mix_metronome(&song, start, rate, block * 1024, out);
                }
                assert!(actual == expected, "start {start}, speed {speed}");
            }
        }
    }
    #[test]
    fn preserve_pitch() {
        let src: Vec<f32> = (0..RATE * 2)
            .flat_map(|i| [(std::f32::consts::TAU * 440. * i as f32 / RATE as f32).sin() * 0.5; 2])
            .collect();
        for speed in [0.4, 0.5, 0.75, 1.25] {
            let mut dsp = Stretch::new(speed).unwrap();
            let mut cursor = 0;
            let mut signal = vec![];
            let mut out = vec![];
            for _ in 0..1000 {
                out.clear();
                dsp.block(&src, &mut cursor, &mut out);
                signal.extend(out.iter().step_by(2).copied());
                if signal.len() >= RATE * 3 / 2 {
                    break;
                }
            }
            let hz = signal[RATE / 2..RATE * 3 / 2]
                .windows(2)
                .filter(|s| s[0] <= 0. && s[1] > 0.)
                .count();
            assert!(hz.abs_diff(440) < 3, "{speed}: {hz}");
        }
    }
    #[test]
    #[ignore = "requires the recordings, FFmpeg and SDL_AUDIODRIVER=dummy"]
    fn transport() {
        assert_eq!(std::env::var("SDL_AUDIODRIVER").unwrap(), "dummy");
        let mut audio = Audio::new();
        let wait = |audio: &Audio, check: &dyn Fn(Clock) -> bool| {
            for _ in 0..700 {
                if let Some(msg) = audio.poll() {
                    let clock = msg.unwrap();
                    if check(clock) {
                        return clock;
                    }
                }
                std::thread::sleep(Duration::from_millis(10))
            }
            panic!("playback timeout")
        };
        // The synth must work without decoding or mixing any recording.
        let mut chart = Song::load(Path::new("songs/honey.json")).unwrap();
        chart.audio = "missing-recording.mp3".into();
        audio.send(Some(Play {
            song: Arc::new(chart),
            start: 1.2,
            speed: 0.75,
            count: false,
            chords_only: true,
            repeat: Some((1., 1.6)),
        }));
        wait(&audio, &|c| c.t > 1.4);
        wait(&audio, &|c| (1.0..1.15).contains(&c.t));
        for file in ["songs/honey.json", "songs/weather.json"] {
            let song = Arc::new(Song::load(Path::new(file)).unwrap());
            let mut p = Play {
                song: song.clone(),
                start: 0.,
                speed: 1.,
                count: true,
                chords_only: false,
                repeat: None,
            };
            audio.send(Some(p.clone()));
            wait(&audio, &|c| c.remaining > 0.);
            wait(&audio, &|c| c.t > 0.1);
            p.start = 15.6;
            p.count = false;
            p.repeat = Some((16., 16.6));
            p.speed = 0.75;
            audio.send(Some(p.clone()));
            wait(&audio, &|c| c.t < 16.);
            audio.set_metronome(true);
            wait(&audio, &|c| c.t > 16.4);
            wait(&audio, &|c| {
                assert!(c.t >= 16., "loop repeated the lead-in");
                c.t < 16.14
            });
            audio.set_metronome(false);
            audio.send(None);
            p.repeat = None;
            p.speed = 0.5;
            p.start = song.duration - 0.4;
            audio.send(Some(p));
            wait(&audio, &|c| c.done);
        }
    }
}
