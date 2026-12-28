// Listens to the microphone in a thread of its own and finds the pitch of a string.
use crate::audio::{Queue, RATE, SDL_AUDIO};
use anyhow::{Result, ensure};
use sdl2::sys;
use std::{
    f32::consts::TAU,
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug)]
pub struct Pitch {
    pub hz: f32,
    // In decibels below the loudest possible sound.
    pub level: f32,
}

// The time between two pitches.
pub const STEP: Duration = Duration::from_millis(50);
// Pitches are found at half the rate of the microphone.
const PITCH_RATE: usize = RATE / 2;
const WINDOW: usize = 4096;

// The match between the sound and itself `lag` samples later, up to 1.
fn likeness(x: &[f32], lag: usize) -> f32 {
    // Separate sums let the compiler use vector instructions.
    const LANES: usize = 8;
    let (mut product, mut power) = ([0.; LANES], [0.; LANES]);
    let (now, later) = (x.as_chunks::<LANES>().0, x[lag..].as_chunks::<LANES>().0);
    for (a, b) in now.iter().zip(later) {
        for i in 0..LANES {
            product[i] += a[i] * b[i];
            power[i] += a[i] * a[i] + b[i] * b[i];
        }
    }
    2. * product.iter().sum::<f32>() / power.iter().sum::<f32>().max(1e-9)
}

// The top of the curve through three points around the highest one.
fn peak(before: f32, top: f32, after: f32) -> f32 {
    let bend = before - 2. * top + after;
    if bend < 0. {
        (0.5 * (before - after) / bend).clamp(-0.5, 0.5)
    } else {
        0.
    }
}

// The McLeod pitch method: the shortest time after which the sound repeats. It needs no
// fundamental, which the microphone picks up weakly for the lowest strings.
pub fn detect(x: &[f32]) -> Option<Pitch> {
    const QUIETEST: f32 = -50.;
    const CLEAREST: f32 = 0.9;
    let rate = PITCH_RATE as f32;
    let (shortest, longest) = (PITCH_RATE / 1000, PITCH_RATE / 60);
    let power = x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32;
    let level = 10. * power.max(1e-12).log10();
    if level < QUIETEST {
        return None;
    }
    let curve: Vec<_> = (0..=longest + 1).map(|lag| likeness(x, lag)).collect();
    let first = curve.iter().position(|&v| v < 0.)?.max(shortest);
    let tops = (first..=longest)
        .filter(|&i| curve[i] > 0. && curve[i - 1] < curve[i] && curve[i] >= curve[i + 1]);
    let best = tops.clone().map(|i| curve[i]).fold(0., f32::max);
    if best < CLEAREST {
        return None;
    }
    let i = tops.clone().find(|&i| curve[i] >= 0.9 * best)?;
    let mut period = i as f32 + peak(curve[i - 1], curve[i], curve[i + 1]);
    // The same error is smaller over several periods.
    let mut count = 2.;
    while count * period < x.len() as f32 / 2. {
        let near = (count * period).round() as usize;
        let around: [f32; 7] = std::array::from_fn(|i| likeness(x, near + i - 3));
        let i = (1..6).max_by(|&a, &b| around[a].total_cmp(&around[b]))?;
        if around[i] < 0.8 {
            break;
        }
        let top = peak(around[i - 1], around[i], around[i + 1]);
        period = ((near + i - 3) as f32 + top) / count;
        count *= 2.;
    }
    let hz = rate / period;
    Some(Pitch { hz, level })
}

// Halves the rate and removes the microphone's offset and rumble below 40 Hz.
struct Filter {
    odd: Option<f32>,
    before: [f32; 4],
}

impl Filter {
    fn new() -> Self {
        Self {
            odd: None,
            before: [0.; 4],
        }
    }

    fn add(&mut self, sample: f32, out: &mut Vec<f32>) {
        let Some(odd) = self.odd.take() else {
            self.odd = Some(sample);
            return;
        };
        let x = (odd + sample) / 2.;
        // A second-order Butterworth high-pass filter.
        let k = (TAU / 2. * 40. / PITCH_RATE as f32).tan();
        let norm = 1. / (1. + std::f32::consts::SQRT_2 * k + k * k);
        let [x1, x2, y1, y2] = self.before;
        let y = norm
            * (x - 2. * x1 + x2
                - 2. * (k * k - 1.) * y1
                - (1. - std::f32::consts::SQRT_2 * k + k * k) * y2);
        self.before = [x, x1, y, y1];
        out.push(y);
    }
}

// Finds a pitch for every `STEP` of sound.
pub struct Listening {
    filter: Filter,
    heard: Vec<f32>,
    fresh: usize,
    // Samples to ignore while the microphone settles.
    skip: usize,
}

impl Listening {
    pub fn new() -> Self {
        Self {
            filter: Filter::new(),
            heard: vec![],
            fresh: 0,
            skip: PITCH_RATE * 3 / 10,
        }
    }

    pub fn add(&mut self, samples: &[f32], mut found: impl FnMut(Option<Pitch>)) {
        let step = PITCH_RATE * STEP.as_millis() as usize / 1000;
        for &sample in samples {
            let before = self.heard.len();
            self.filter.add(sample, &mut self.heard);
            if self.heard.len() == before {
                continue;
            }
            if self.skip > 0 {
                self.skip -= 1;
                self.heard.clear();
                continue;
            }
            self.fresh += 1;
            if self.fresh >= step && self.heard.len() >= WINDOW {
                self.fresh = 0;
                self.heard.drain(..self.heard.len() - WINDOW);
                found(detect(&self.heard));
            }
        }
    }
}

struct Microphone(sys::SDL_AudioDeviceID);

impl Microphone {
    fn open() -> Result<Self> {
        let _lock = SDL_AUDIO.lock().unwrap();
        unsafe {
            ensure!(
                sys::SDL_InitSubSystem(sys::SDL_INIT_AUDIO) == 0,
                sdl2::get_error()
            );
            let mut spec: sys::SDL_AudioSpec = std::mem::zeroed();
            spec.freq = RATE as i32;
            spec.format = sys::AUDIO_F32SYS as sys::SDL_AudioFormat;
            // The handheld's microphone gives no sound in stereo.
            spec.channels = 1;
            spec.samples = 1024;
            let id = sys::SDL_OpenAudioDevice(std::ptr::null(), 1, &spec, std::ptr::null_mut(), 0);
            if id == 0 {
                let error = sdl2::get_error();
                sys::SDL_QuitSubSystem(sys::SDL_INIT_AUDIO);
                anyhow::bail!(error);
            }
            sys::SDL_PauseAudioDevice(id, 0);
            Ok(Self(id))
        }
    }

    fn read(&self, samples: &mut [f32]) -> usize {
        let bytes = std::mem::size_of_val(samples) as u32;
        // SDL writes at most this many bytes.
        let read = unsafe { sys::SDL_DequeueAudio(self.0, samples.as_mut_ptr().cast(), bytes) };
        read as usize / size_of::<f32>()
    }

    fn lost(&self) -> bool {
        let status = unsafe { sys::SDL_GetAudioDeviceStatus(self.0) };
        status == sys::SDL_AudioStatus::SDL_AUDIO_STOPPED
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        let _lock = SDL_AUDIO.lock().unwrap();
        unsafe {
            sys::SDL_CloseAudioDevice(self.0);
            sys::SDL_QuitSubSystem(sys::SDL_INIT_AUDIO);
        }
    }
}

const NOTE_SECONDS: f32 = 1.5;

// A plucked note in stereo. Small speakers can't play the lowest strings' fundamental, so
// it has strong overtones.
fn note(hz: f32) -> Vec<f32> {
    let length = (NOTE_SECONDS * RATE as f32) as usize;
    let sample = |i: usize| {
        let t = i as f32 / RATE as f32;
        let ends = (t / 0.005).min((NOTE_SECONDS - t) / 0.1).min(1.);
        let tones = (1..=6).map(|k| {
            let k = k as f32;
            (TAU * (hz * k * t).fract()).sin() * (-t * (0.6 + 0.5 * k)).exp() / k
        });
        tones.sum::<f32>() * ends * 0.35
    };
    (0..length).flat_map(|i| [sample(i); 2]).collect()
}

// What the thread reports: a pitch or none, or that there is no microphone.
pub type Heard = Result<Option<Pitch>, String>;

pub struct Listener {
    // Notes to play. The thread ends when this is gone.
    notes: Option<mpsc::Sender<f32>>,
    pub heard: mpsc::Receiver<Heard>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    pub fn start() -> Self {
        let (notes, wanted) = mpsc::channel();
        let (send, heard) = mpsc::channel();
        let thread = std::thread::spawn(move || listen(&wanted, &send));
        Self {
            notes: Some(notes),
            heard,
            thread: Some(thread),
        }
    }

    pub fn play(&self, hz: f32) {
        if let Some(notes) = &self.notes {
            let _ = notes.send(hz);
        }
    }
}

// Waits for the thread, so that the microphone is closed.
impl Drop for Listener {
    fn drop(&mut self) {
        self.notes = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn listen(wanted: &mpsc::Receiver<f32>, heard: &mpsc::Sender<Heard>) {
    // The device takes about this long to play the end of a note after its queue is empty.
    const ECHO: Duration = Duration::from_millis(250);
    const RETRY: Duration = Duration::from_secs(1);
    let mut microphone = None;
    let mut listening = Listening::new();
    let mut opened = Instant::now() - RETRY;
    let mut read_at = Instant::now();
    let mut playing: Option<(Queue, Instant)> = None;
    let mut samples = [0.; 4096];
    loop {
        match wanted.recv_timeout(Duration::from_millis(15)) {
            Ok(hz) => {
                playing = None;
                let queue = Queue::open().and_then(|queue| {
                    queue.push(&note(hz))?;
                    queue.resume();
                    Ok(queue)
                });
                match queue {
                    Ok(queue) => {
                        let length = Duration::from_secs_f32(NOTE_SECONDS) + ECHO;
                        playing = Some((queue, Instant::now() + length));
                    }
                    Err(e) => eprintln!("Could not play the note: {e:#}"),
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if playing
            .as_ref()
            .is_some_and(|(_, end)| *end < Instant::now())
        {
            playing = None;
            listening = Listening::new();
        }
        let Some(open) = &microphone else {
            if opened.elapsed() >= RETRY {
                opened = Instant::now();
                match Microphone::open() {
                    Ok(open) => {
                        microphone = Some(open);
                        listening = Listening::new();
                        read_at = Instant::now();
                    }
                    Err(e) => {
                        let _ = heard.send(Err(format!("{e:#}")));
                    }
                }
            }
            continue;
        };
        loop {
            let read = Microphone::read(open, &mut samples);
            if read == 0 {
                break;
            }
            read_at = Instant::now();
            // The microphone hears the note too.
            if playing.is_none() {
                listening.add(&samples[..read], |pitch| {
                    let _ = heard.send(Ok(pitch));
                });
            }
        }
        // Sound can stop after the device was asleep.
        if open.lost() || read_at.elapsed() > RETRY {
            microphone = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // One second of a string, at the rate of the microphone.
    fn string(hz: f32, overtones: &[f32], noise: f32) -> Vec<f32> {
        let mut random = 1_u32;
        let sample = |i| {
            let t = i as f32 / RATE as f32;
            let tones = overtones.iter().enumerate().map(|(k, volume)| {
                let k = (k + 1) as f32;
                volume * (TAU * (hz * k * t).fract() + k).sin()
            });
            random = random.wrapping_mul(1664525).wrapping_add(1013904223);
            let hiss = (random >> 8) as f32 / (1 << 23) as f32 - 1.;
            // The microphone's offset.
            tones.sum::<f32>() * 0.1 * (-t).exp() + hiss * noise - 0.18
        };
        (0..RATE).map(sample).collect()
    }

    fn pitches(samples: &[f32]) -> Vec<Option<Pitch>> {
        let mut found = vec![];
        let mut listening = Listening::new();
        // The sound comes in parts of any size.
        for part in samples.chunks(1023) {
            listening.add(part, |pitch| found.push(pitch));
        }
        found
    }

    #[test]
    fn finds_every_string_within_a_cent() {
        for hz in [
            65.41, 82.41, 81.72, 110., 146.83, 196., 246.94, 329.63, 659.26,
        ] {
            for overtones in [&[1., 0.5, 0.3][..], &[0.03, 1., 0.7, 0.5, 0.3], &[1.]] {
                let found = pitches(&string(hz, overtones, 0.003));
                assert!(found.len() > 8, "{}", found.len());
                for pitch in found {
                    let pitch = pitch.unwrap_or_else(|| panic!("{hz} {overtones:?}"));
                    let cents = 1200. * (pitch.hz / hz).log2();
                    assert!(cents.abs() < 1., "{hz} {overtones:?}: {cents}");
                }
            }
        }
    }

    #[test]
    fn hears_no_pitch_in_noise_or_silence() {
        for noise in [0., 0.02, 0.3] {
            let found = pitches(&string(110., &[], noise));
            assert!(found.len() > 8 && found.iter().all(Option::is_none));
        }
    }

    #[test]
    fn plays_the_note_it_listens_for() {
        for hz in [82.41, 329.63] {
            let mono: Vec<_> = note(hz).iter().step_by(2).copied().collect();
            assert!(mono.iter().all(|v| v.abs() < 1.));
            let pitch = pitches(&mono)[5].unwrap();
            assert!((1200. * (pitch.hz / hz).log2()).abs() < 1.);
        }
    }
}
