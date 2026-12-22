use crate::{audio::RATE, song::Song};

// Standard guitar tuning, low E through high E. Keep the bass and octave
// doublings from the diagram, including inversions and partial chords.
fn frequencies(shape: &str) -> Vec<f32> {
    [40, 45, 50, 55, 59, 64]
        .into_iter()
        .zip(shape.bytes())
        .filter(|&(_, fret)| fret != b'x')
        .map(|(open, fret)| {
            let midi = open + (fret - b'0') as i32;
            440. * 2_f32.powf((midi - 69) as f32 / 12.)
        })
        .collect()
}

struct Chord {
    frame: usize,
    notes: Vec<f32>,
}

pub struct Synth {
    chords: Vec<Chord>,
    end: usize,
}

impl Synth {
    pub fn new(song: &Song, start: f64, end: f64, rate: f64) -> Self {
        let frame = |t: f64| ((t - start).max(0.) * rate).round() as usize;
        let mut chords = Vec::new();
        // Start on the current beat so a seek into a held chord sounds immediately.
        let first = song.grid.partition_point(|&t| t <= start).saturating_sub(1);
        let mut active = 0;
        for (i, &time) in song.grid.iter().enumerate().skip(first) {
            if time >= end {
                break;
            }
            let previous = active;
            while active + 1 < song.chords.len() && song.chord(active + 1) as usize <= i {
                active += 1;
            }
            if i != first && active == previous && !i.is_multiple_of(song.beats_per_bar) {
                continue;
            }
            let name = &song.chords[active].2;
            chords.push(Chord {
                frame: frame(time),
                notes: frequencies(&song.shapes[name]),
            });
        }
        Self {
            chords,
            end: frame(end),
        }
    }

    pub fn render(&self, offset: usize, out: &mut [f32]) {
        out.fill(0.);
        let frames = out.as_chunks_mut::<2>().0;
        let first = self
            .chords
            .partition_point(|c| c.frame <= offset)
            .saturating_sub(1);
        for (i, chord) in self.chords.iter().enumerate().skip(first) {
            if chord.frame >= offset + frames.len() {
                break;
            }
            let end = self.chords.get(i + 1).map_or(self.end, |c| c.frame);
            let from = chord.frame.max(offset);
            let to = end.min(offset + frames.len());
            let gain = 0.27 / (chord.notes.len().max(1) as f32).sqrt();
            for (j, pair) in frames[from - offset..to - offset].iter_mut().enumerate() {
                // Envelopes and oscillators run at output speed. Only the
                // distance between chord attacks changes with practice speed.
                let t = (from + j - chord.frame) as f32 / RATE as f32;
                let left = (end - from - j) as f32 / RATE as f32;
                let attack = 1. - (-180. * t).exp();
                let release = (left / 0.045).min(1.);
                let sustain = 0.38 + 0.62 * (-1.6 * t).exp();
                let brightness = 0.22 * (-3. * t).exp();
                let mut sound = 0.;
                for &hz in &chord.notes {
                    let phase = std::f32::consts::TAU * hz * t;
                    sound += phase.sin() + brightness * (phase * 2.).sin();
                }
                pair.fill(gain * attack * release * sustain * sound);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standard_tuning_uses_frets_and_skips_muted_strings() {
        let notes = frequencies("x02220");
        assert_eq!(notes.len(), 5);
        for (hz, expected) in notes.iter().zip([110., 164.81, 220., 277.18, 329.63]) {
            assert!((hz - expected).abs() < 0.01);
        }
    }

    #[test]
    fn chart_timing_seeks_and_speed() {
        let mut song = Song::load("songs/honey.json".as_ref()).unwrap();
        song.chords = vec![(1, 1, "A".into()), (1, 3, "E".into())];
        let mut reference = None;
        for speed in [1., 0.4, 1.25] {
            let rate = RATE as f64 / speed;
            let synth = Synth::new(&song, 0., song.bar(2), rate);
            assert_eq!(synth.chords.len(), 3);
            for (chord, beat) in synth.chords.iter().zip([0, 2, 4]) {
                assert_eq!(chord.frame, (song.grid[beat] * rate).round() as usize);
            }
            let mut samples = vec![0.; 8192];
            let attack = synth.chords[0].frame;
            synth.render(attack - 100, &mut samples);
            assert!(samples[..200].iter().all(|&v| v == 0.));
            assert!(samples.iter().any(|v| v.abs() > 0.1));
            assert!(samples == *reference.get_or_insert_with(|| samples.clone()));

            let seek = Synth::new(&song, song.grid[3] + 0.1, song.bar(1), rate);
            assert_eq!(seek.chords.len(), 1);
            assert_eq!(seek.chords[0].frame, 0);
            assert_eq!(seek.chords[0].notes, frequencies("022100"));
            let mut split = vec![0.; 8192];
            for (i, block) in split.chunks_mut(2048).enumerate() {
                seek.render(i * 1024, block);
            }
            synth.render(synth.chords[1].frame, &mut samples);
            assert!(samples == split);
        }
    }
}
