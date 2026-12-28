use crate::{
    mixer::{Levels, Mixer},
    song::Song,
    synth::Synth,
};
use anyhow::{Context as _, Result, ensure};
use sdl2::sys;
use std::{
    ffi::c_void,
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
pub const RATE: usize = 44100;
pub fn decode(path: &Path) -> Result<Vec<f32>> {
    if let Some(samples) = crate::wav::read(path)? {
        return Ok(samples);
    }
    let result = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-i"])
        .arg(path)
        .args(["-vn", "-ac", "2", "-ar", "44100", "-f", "f32le", "-"])
        .output()
        .context("Could not run ffmpeg")?;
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
    fn new(speed: f64, semitones: i8) -> Result<Self> {
        // Realtime, single threaded, stereo together, R3 finer engine.
        unsafe {
            let pitch = 2_f64.powf(f64::from(semitones) / 12.);
            let s = rubberband_new(RATE as u32, 2, 0x30010001, 1. / speed, pitch);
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
// A fresh processor starts at a seek, loop return or unmute. Only the recording
// goes through Rubber Band. Synth voices are pitched directly at their source.
#[derive(Default)]
struct Recording {
    stretch: Option<Stretch>,
    cursor: usize,
}

impl Recording {
    fn block(
        &mut self,
        samples: &[f32],
        frame: usize,
        speed: f64,
        semitones: i8,
        out: &mut Vec<f32>,
    ) -> Result<()> {
        if samples.is_empty() || (speed == 1. && semitones == 0) {
            let start = (frame * 2).min(samples.len());
            out.extend_from_slice(&samples[start..(start + 2048).min(samples.len())]);
            out.resize(2048, 0.);
        } else {
            if self.stretch.is_none() {
                self.cursor = ((frame as f64 * speed).round() as usize).min(samples.len() / 2);
                self.stretch = Some(Stretch::new(speed, semitones)?);
            }
            self.stretch
                .as_mut()
                .unwrap()
                .block(samples, &mut self.cursor, out);
        }
        Ok(())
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
    pub semitones: i8,
    pub count: bool,
    pub repeat: Option<(f64, f64)>,
}
#[derive(Default, Clone, Copy)]
pub struct Clock {
    pub t: f64,
    pub remaining: f64,
    pub done: bool,
}
pub struct Audio {
    levels: Arc<Mutex<Levels>>,
    // Milliseconds from queueing sound to hearing it.
    delay: Arc<AtomicUsize>,
    tx: mpsc::Sender<(u64, Option<Play>)>,
    rx: mpsc::Receiver<(u64, Result<Clock>)>,
    id: u64,
}
impl Audio {
    #[cfg(test)]
    pub fn disconnected() -> Self {
        Self {
            levels: Arc::default(),
            delay: Arc::default(),
            tx: mpsc::channel().0,
            rx: mpsc::channel().1,
            id: 0,
        }
    }

    pub fn new() -> Self {
        let (tx, cmd) = mpsc::channel();
        let (status, rx) = mpsc::channel();
        let levels = Arc::new(Mutex::new(Mixer::default().levels()));
        let worker_levels = levels.clone();
        let delay = Arc::new(AtomicUsize::new(0));
        let worker_delay = delay.clone();
        std::thread::spawn(move || {
            let mut cached = None;
            let mut next = cmd.recv();
            while let Ok((id, opt)) = next {
                if let Some(play) = opt {
                    match stream(
                        &play,
                        &mut cached,
                        &cmd,
                        &status,
                        id,
                        &worker_levels,
                        &worker_delay,
                    ) {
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
            levels,
            delay,
        }
    }
    pub fn set_levels(&self, levels: Levels) {
        *self.levels.lock().unwrap() = levels;
    }
    pub fn set_delay(&self, milliseconds: usize) {
        self.delay.store(milliseconds, Ordering::Relaxed);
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
// Ramp each gain over the first few milliseconds of a block to avoid clicks.
fn gain(from: f32, to: f32, frame: usize) -> f32 {
    from + (to - from) * (frame as f32 / 220.).min(1.)
}

fn add_track(out: &mut [f32], track: &[f32], from: f32, to: f32) {
    for (i, (dst, sample)) in out.iter_mut().zip(track).enumerate() {
        *dst += sample * gain(from, to, i / 2);
    }
}

fn recording<'a>(
    song: &Arc<Song>,
    cached: &'a mut Option<(Arc<Song>, Vec<f32>)>,
) -> Result<&'a [f32]> {
    if !cached.as_ref().is_some_and(|(s, _)| Arc::ptr_eq(s, song)) {
        *cached = Some((song.clone(), decode(&song.audio)?));
    }
    Ok(&cached.as_ref().unwrap().1)
}

// Both playback and export supply stereo recording samples (or silence).
// Apply the same per-channel gains, synth voices and chart clicks to each block.
struct Backing<'a> {
    song: &'a Song,
    start: f64,
    rate: f64,
    synth: Synth,
    track: Vec<f32>,
}

impl<'a> Backing<'a> {
    fn new(song: &'a Song, start: f64, end: f64, rate: f64, semitones: i8) -> Self {
        Self {
            song,
            start,
            rate,
            synth: Synth::new(song, start, end, rate, semitones),
            track: Vec::with_capacity(2048),
        }
    }

    fn mix(
        &mut self,
        out: &mut [f32],
        produced: usize,
        previous: Levels,
        mix: Levels,
        loop_frames: Option<usize>,
    ) {
        self.track.resize(out.len(), 0.);
        let track = &mut self.track;
        for (i, sample) in out.iter_mut().enumerate() {
            *sample *= gain(previous.recording, mix.recording, i / 2);
        }
        if mix.chords > 0. || previous.chords > 0. {
            self.synth.render_chords(produced, track);
            add_track(out, track, previous.chords, mix.chords);
        }
        if mix.melody > 0. || previous.melody > 0. {
            self.synth.render_melody(produced, track);
            add_track(out, track, previous.melody, mix.melody);
        }
        if mix.instrumental > 0. || previous.instrumental > 0. {
            self.synth.render_instrumental(produced, track);
            add_track(out, track, previous.instrumental, mix.instrumental);
        }
        if let Some(len) = loop_frames {
            for (i, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let gain = (produced + i).min(len - produced - i).min(128) as f32 / 128.;
                for v in pair {
                    *v *= gain
                }
            }
        }
        if mix.metronome > 0. || previous.metronome > 0. {
            track.fill(0.);
            mix_metronome(self.song, self.start, self.rate, produced, track);
            add_track(out, track, previous.metronome, mix.metronome);
        }
    }
}

pub fn export_audio(
    song: &Song,
    levels: Levels,
    count_in: bool,
    semitones: i8,
    duration: f64,
    mut writer: impl std::io::Write,
) -> Result<()> {
    let frames = (duration * RATE as f64).round() as usize;
    let mut bytes = Vec::with_capacity(8192);
    let mut write = |samples: &[f32]| {
        bytes.clear();
        bytes.extend(samples.iter().flat_map(|v| v.clamp(-1., 1.).to_le_bytes()));
        writer.write_all(&bytes)
    };
    let mut remaining = frames;
    if count_in {
        let intro = clicks(song, 0., 1.);
        let n = remaining.min(intro.len() / 2);
        let mut out = vec![0.; n * 2];
        add_track(&mut out, &intro[..2 * n], levels.count, levels.count);
        write(&out)?;
        remaining -= n;
    }
    if remaining == 0 {
        return Ok(());
    }
    let recording = if levels.recording > 0. {
        decode(&song.audio)?
    } else {
        Vec::new()
    };
    let mut backing = Backing::new(song, 0., song.duration, RATE as f64, semitones);
    let mut source = Recording::default();
    let mut out = Vec::with_capacity(2048);
    let mut frame = 0;
    while frame < remaining {
        out.clear();
        source.block(&recording, frame, 1., semitones, &mut out)?;
        if out.is_empty() {
            continue;
        }
        out.truncate(2 * (remaining - frame));
        backing.mix(&mut out, frame, levels, levels, None);
        write(&out)?;
        frame += out.len() / 2;
    }
    Ok(())
}

// The audio device can take queued sound in bursts of 100 ms or more. This moves
// the position forward with the system clock and pulls it toward the queue's
// position over about a second, so scrolling is even and stays with the sound.
#[derive(Default)]
struct Position {
    frames: f64,
}
impl Position {
    // Keeps the position close to the queue's when the device stalls.
    const MAX_LEAD: f64 = 4096.;

    fn advance(&mut self, queue_frames: usize, seconds: f64) -> usize {
        let target = queue_frames as f64;
        let next = self.frames + seconds * RATE as f64;
        let next = next + (target - next) * seconds.min(1.);
        self.frames = next.min(target + Self::MAX_LEAD).max(self.frames);
        self.frames as usize
    }
}

// Stereo output that plays what is pushed to it, starting paused. The sdl2 crate only
// works on the thread that opened the window. SDL lets any thread use an audio device.
pub struct Queue(sys::SDL_AudioDeviceID);

// Hold this to open or close a sound device. SDL starts and stops its audio with the first
// and last one, and only one thread at a time may do that.
pub static SDL_AUDIO: Mutex<()> = Mutex::new(());

impl Queue {
    pub fn open() -> Result<Self> {
        let _lock = SDL_AUDIO.lock().unwrap();
        unsafe {
            ensure!(
                sys::SDL_InitSubSystem(sys::SDL_INIT_AUDIO) == 0,
                sdl2::get_error()
            );
            let mut spec: sys::SDL_AudioSpec = std::mem::zeroed();
            spec.freq = RATE as i32;
            spec.format = sys::AUDIO_F32SYS as sys::SDL_AudioFormat;
            spec.channels = 2;
            spec.samples = 512;
            // SDL converts the sound if the device needs another format.
            let id = sys::SDL_OpenAudioDevice(std::ptr::null(), 0, &spec, std::ptr::null_mut(), 0);
            if id == 0 {
                let error = sdl2::get_error();
                sys::SDL_QuitSubSystem(sys::SDL_INIT_AUDIO);
                anyhow::bail!(error);
            }
            Ok(Self(id))
        }
    }

    pub fn resume(&self) {
        unsafe { sys::SDL_PauseAudioDevice(self.0, 0) }
    }

    // Stereo frames that the device has not taken yet.
    fn frames(&self) -> usize {
        unsafe { sys::SDL_GetQueuedAudioSize(self.0) as usize / 8 }
    }

    pub fn push(&self, samples: &[f32]) -> Result<()> {
        let bytes = std::mem::size_of_val(samples) as u32;
        // SDL copies the samples before it returns.
        let result = unsafe { sys::SDL_QueueAudio(self.0, samples.as_ptr().cast(), bytes) };
        ensure!(result == 0, sdl2::get_error());
        Ok(())
    }
}
impl Drop for Queue {
    fn drop(&mut self) {
        let _lock = SDL_AUDIO.lock().unwrap();
        unsafe {
            sys::SDL_CloseAudioDevice(self.0);
            sys::SDL_QuitSubSystem(sys::SDL_INIT_AUDIO);
        }
    }
}

fn stream(
    p: &Play,
    cached: &mut Option<(Arc<Song>, Vec<f32>)>,
    cmd: &mpsc::Receiver<Msg>,
    status: &mpsc::Sender<(u64, Result<Clock>)>,
    id: u64,
    levels: &Mutex<Levels>,
    delay: &AtomicUsize,
) -> Result<Option<Msg>> {
    let mut previous = *levels.lock().unwrap();
    if previous.recording > 0. {
        recording(&p.song, cached)?;
    }
    let queue = Queue::open()?;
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
    let mut position = Position::default();
    let mut updated = Instant::now();
    // When the last sound left the queue. It is still to be heard after the delay.
    let mut drained = None;
    let mut empty = false;
    loop {
        let mut backing = Backing::new(&p.song, start, end, rate, p.semitones);
        let len = frames(end - start).max(1);
        let mut source = Recording::default();
        let mut produced = 0;
        loop {
            match cmd.try_recv() {
                Ok(msg) => return Ok(Some(msg)),
                Err(mpsc::TryRecvError::Disconnected) => return Ok(None),
                _ => {}
            }
            let queued = queue.frames();
            // SDL plays silence without reporting it when the queue runs out.
            let ran_out = running && queued == 0 && produced < len;
            if ran_out && !empty {
                eprintln!("The sound ran out at {:.1} s", sent as f64 / RATE as f64);
            }
            empty = ran_out;
            if !running && (queued >= 4096 || produced == len) {
                queue.resume();
                running = true;
                updated = Instant::now();
            }
            if produced == len && p.repeat.is_some() {
                break;
            }
            if running {
                let now = Instant::now();
                let elapsed = position
                    .advance(sent - queued, (now - updated).as_secs_f64())
                    .min(sent);
                updated = now;
                if produced == len && queued == 0 {
                    drained.get_or_insert(now);
                }
                let delay = Duration::from_millis(delay.load(Ordering::Relaxed) as u64)
                    .saturating_sub(drained.map_or(Duration::ZERO, |at| now - at));
                let elapsed = elapsed.saturating_sub((delay.as_secs_f64() * RATE as f64) as usize);
                let played = elapsed.saturating_sub(intro.len() / 2);
                let done = drained.is_some() && delay.is_zero();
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
            }
            if queued > 6144 || produced == len {
                std::thread::sleep(Duration::from_millis(6));
                continue;
            }
            out.clear();
            let mix = *levels.lock().unwrap();
            if pre < intro.len() {
                let z = (pre + 2048).min(intro.len());
                out.resize(z - pre, 0.);
                add_track(&mut out, &intro[pre..z], previous.count, mix.count);
                pre = z;
            } else {
                if mix.recording > 0. || previous.recording > 0. {
                    let data = recording(&p.song, cached)?;
                    let sample =
                        |t: f64| 2 * ((t * RATE as f64).round() as usize).min(data.len() / 2);
                    let src = &data[sample(start)..sample(end)];
                    ensure!(!src.is_empty(), "Empty playback range");
                    source.block(src, produced, p.speed, p.semitones, &mut out)?;
                    if out.is_empty() {
                        continue;
                    }
                    out.truncate(2 * (len - produced));
                } else {
                    source = Recording::default();
                    out.resize(2 * (len - produced).min(1024), 0.);
                }
                backing.mix(&mut out, produced, previous, mix, p.repeat.map(|_| len));
                produced += out.len() / 2;
            }
            previous = mix;
            for sample in &mut out {
                *sample = sample.clamp(-1., 1.);
            }
            if !out.is_empty() {
                queue.push(&out)?;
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
    fn position_is_even_when_the_device_takes_audio_in_bursts() {
        let (step, burst) = (0.006, 0.1);
        let mut position = Position::default();
        let mut previous = 0;
        for i in 1..5000 {
            let time = i as f64 * step;
            let queue = ((time / burst).floor() * burst * RATE as f64) as usize;
            let frames = position.advance(queue, step);
            if time > 5. {
                let speed = (frames - previous) as f64 / (step * RATE as f64);
                assert!((0.9..1.1).contains(&speed), "{speed} at {time}");
                let offset = frames as f64 / RATE as f64 - time;
                assert!(offset.abs() < burst, "{offset} at {time}");
            }
            previous = frames;
        }
    }

    #[test]
    fn position_error_does_not_build_up_when_the_device_clock_is_fast_or_slow() {
        let (step, burst) = (0.006, 0.1);
        for rate in [0.99, 1.01] {
            let mut position = Position::default();
            for i in 1..100_000 {
                let played = i as f64 * step * rate;
                let queue = ((played / burst).floor() * burst * RATE as f64) as usize;
                let offset = position.advance(queue, step) as f64 / RATE as f64 - played;
                assert!(offset.abs() < burst + 0.015, "{offset} after {played}");
            }
        }
    }

    #[test]
    fn position_stops_near_the_queue_when_the_device_stalls() {
        let mut position = Position::default();
        for _ in 0..1000 {
            position.advance(RATE, 0.006);
        }
        let limit = RATE + Position::MAX_LEAD as usize;
        assert!((RATE..=limit).contains(&position.advance(RATE, 0.006)));
    }

    #[test]
    fn export_count_in_and_song_clicks_have_independent_timing_and_gain() {
        let song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        let intro = clicks(&song, 0., 1.);
        let mut beat = vec![0.; 4098];
        mix_metronome(&song, 0., RATE as f64, 0, &mut beat);
        assert!(beat.iter().any(|&v| v != 0.));
        let levels = Levels {
            count: 0.25,
            metronome: 0.5,
            ..Levels::default()
        };
        for count in [false, true] {
            let mut expected = if count {
                intro.iter().map(|v| v * 0.25).collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            expected.extend(beat.iter().map(|v| v * 0.5));
            let mut bytes = Vec::new();
            let duration = expected.len() as f64 / (2 * RATE) as f64;
            export_audio(&song, levels, count, 0, duration, &mut bytes).unwrap();
            let samples = bytes
                .as_chunks::<4>()
                .0
                .iter()
                .copied()
                .map(f32::from_le_bytes);
            assert!(samples.eq(expected));
        }
    }

    #[test]
    fn live_mix_ramps_both_channels_together() {
        let mut out = vec![0.25; 2048];
        add_track(&mut out, &[0.5; 2048], 0., 0.5);
        assert_eq!(out[0], 0.25);
        assert_eq!(out[220], 0.375);
        assert_eq!(out[440], 0.5);
        assert!(out.as_chunks::<2>().0.iter().all(|pair| pair[0] == pair[1]));
        add_track(&mut out, &[0.5; 2048], 0.5, 0.);
        assert!(out.iter().all(|&s| (s - 0.5).abs() < 1e-6));
    }

    #[test]
    fn metronome_tracks_chart_beats_across_blocks_and_restarts() {
        let song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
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
    fn speed_and_pitch_are_independent() {
        let src: Vec<f32> = (0..RATE * 2)
            .flat_map(|i| [(std::f32::consts::TAU * 440. * i as f32 / RATE as f32).sin() * 0.5; 2])
            .collect();
        for (speed, shift, expected) in [
            (0.4, 0, 440),
            (0.5, 0, 440),
            (0.75, 0, 440),
            (1.25, 0, 440),
            (1., -2, 392),
            (0.75, 2, 494),
            (1., 12, 880),
            (1., -12, 220),
        ] {
            let mut dsp = Stretch::new(speed, shift).unwrap();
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
            assert!(hz.abs_diff(expected) < 3, "{speed} {shift}: {hz}");
        }
    }
    // SDL works in one thread at a time, so this runs as part of the transport test.
    fn check_delay(audio: &mut Audio, song: &Arc<Song>) {
        audio.set_levels(Levels {
            recording: 0.,
            ..Mixer::default().levels()
        });
        // Returns the time to reach a point near the end, and then the end.
        let mut run = |delay| {
            audio.set_delay(delay);
            audio.send(Some(Play {
                song: song.clone(),
                start: song.duration - 1.,
                speed: 1.,
                semitones: 0,
                count: false,
                repeat: None,
            }));
            let began = Instant::now();
            let (mut near, mut last) = (None, 0.);
            while began.elapsed() < Duration::from_secs(5) {
                if let Some(clock) = audio.poll() {
                    let clock = clock.unwrap();
                    assert!(clock.t >= last, "{} after {last}", clock.t);
                    if clock.t >= song.duration - 0.3 {
                        near.get_or_insert(began.elapsed().as_secs_f64());
                    }
                    if clock.done {
                        assert!(last > song.duration - 0.06, "{last}");
                        return (near.unwrap(), began.elapsed().as_secs_f64());
                    }
                    last = clock.t;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            panic!("playback timeout");
        };
        let (plain, delayed) = (run(0), run(200));
        assert!(
            (delayed.0 - plain.0 - 0.2).abs() < 0.05,
            "{plain:?} {delayed:?}"
        );
        assert!(
            (delayed.1 - plain.1 - 0.2).abs() < 0.05,
            "{plain:?} {delayed:?}"
        );
        audio.set_delay(0);
    }

    #[test]
    #[ignore = "requires FFmpeg and SDL_AUDIODRIVER=dummy"]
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
        let mut chart = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        chart.audio = "missing-recording.mp3".into();
        let mut mixer = Mixer::default();
        mixer.toggle_chords_only();
        audio.set_levels(mixer.levels());
        audio.send(Some(Play {
            song: Arc::new(chart),
            start: 1.2,
            speed: 0.75,
            semitones: -2,
            count: false,
            repeat: Some((1., 1.6)),
        }));
        wait(&audio, &|c| c.t > 1.4);
        wait(&audio, &|c| (1.0..1.15).contains(&c.t));
        audio.send(None);
        mixer.toggle_chords_only();
        audio.set_levels(mixer.levels());
        let song = Arc::new(Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap());
        let mut p = Play {
            song: song.clone(),
            start: 0.,
            speed: 1.,
            semitones: 0,
            count: true,
            repeat: None,
        };
        audio.send(Some(p.clone()));
        wait(&audio, &|c| c.remaining > 0.);
        wait(&audio, &|c| c.t > 0.1);
        p.start = 15.6;
        p.count = false;
        p.repeat = Some((16., 16.6));
        p.speed = 0.75;
        p.semitones = -2;
        audio.send(Some(p.clone()));
        wait(&audio, &|c| c.t < 16.);
        mixer.metronome.enabled = true;
        mixer.chords.enabled = true;
        mixer.melody.enabled = true;
        audio.set_levels(mixer.levels());
        wait(&audio, &|c| c.t > 16.4);
        wait(&audio, &|c| {
            assert!(c.t >= 16., "loop repeated the lead-in");
            c.t < 16.14
        });
        mixer = Mixer::default();
        audio.set_levels(mixer.levels());
        audio.send(None);
        p.repeat = None;
        p.speed = 0.5;
        p.start = song.duration - 0.4;
        audio.send(Some(p));
        wait(&audio, &|c| c.done);
        check_delay(&mut audio, &song);
        // The calibration metronome has no recording, and it loops.
        let beats = Arc::new(Song::metronome(0.25, 4));
        audio.set_levels(Levels {
            metronome: 1.,
            ..Levels::default()
        });
        audio.send(Some(Play {
            repeat: Some((0., beats.duration)),
            song: beats,
            start: 0.,
            speed: 1.,
            semitones: 0,
            count: false,
        }));
        wait(&audio, &|c| c.t > 0.8);
        wait(&audio, &|c| c.t < 0.2);
    }
}
