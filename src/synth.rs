use crate::{audio::RATE, song::Song};

fn frequency(midi: u8, semitones: i8) -> f32 {
    440. * 2_f32.powf((midi as f32 + semitones as f32 - 69.) / 12.)
}

// Standard guitar tuning, low E through high E. Keep the bass and octave
// doublings from the diagram, including inversions and partial chords.
fn frequencies(shape: &str, semitones: i8) -> Vec<f32> {
    [40, 45, 50, 55, 59, 64]
        .into_iter()
        .zip(shape.bytes())
        .filter(|&(_, fret)| fret != b'x')
        .map(|(open, fret)| frequency(open + (fret - b'0'), semitones))
        .collect()
}

struct Chord {
    frame: usize,
    notes: Vec<f32>,
}

struct Note {
    start: usize,
    end: usize,
    hz: f32,
    log_rate: f64,
    phase: f64,
    attack: usize,
    release: usize,
}

impl Note {
    // Integrate frequency for a constant rate in semitones. Absolute frame
    // positions keep the glide continuous across arbitrary audio buffers.
    fn phase_at(&self, frame: usize) -> f64 {
        let t = (frame - self.start) as f64 / RATE as f64;
        let elapsed = if self.log_rate == 0. {
            t
        } else {
            (self.log_rate * t).exp_m1() / self.log_rate
        };
        self.phase + std::f64::consts::TAU * f64::from(self.hz) * elapsed
    }
}

pub struct Synth {
    melody: Vec<Note>,
    instrumental: Vec<Note>,
    chords: Vec<Chord>,
    end: usize,
}

impl Synth {
    pub fn new(song: &Song, start: f64, end: f64, rate: f64, semitones: i8) -> Self {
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
                notes: frequencies(&song.shapes[name], semitones),
            });
        }
        let append = |out: &mut Vec<Note>, notes: &[crate::song::TimedNote]| {
            for n in notes {
                let attack = frame(n.start);
                let release = frame(n.end.min(end));
                if attack >= release {
                    continue;
                }
                let mut phase = 0.;
                let mut points = n.points();
                let mut previous = points.next().unwrap();
                for next in points {
                    let (from, pitch) = previous;
                    let (to, target) = next;
                    previous = next;
                    let on = frame(from);
                    let off = frame(to.min(end));
                    if on >= off {
                        continue;
                    }
                    // Use the original slope even when seeking or looping mid-slide.
                    let semis = f64::from(target) - f64::from(pitch);
                    let slope = semis * std::f64::consts::LN_2 / (12. * (to - from));
                    let hz =
                        frequency(pitch, semitones) * (slope * (start - from).max(0.)).exp() as f32;
                    let note = Note {
                        start: on,
                        end: off,
                        hz,
                        phase,
                        attack,
                        release,
                        log_rate: slope * RATE as f64 / rate,
                    };
                    phase = note.phase_at(off) % std::f64::consts::TAU;
                    out.push(note);
                }
            }
        };
        let mut melody = Vec::new();
        append(&mut melody, &song.notes);
        let mut instrumental = Vec::new();
        for part in &song.instrumentals {
            append(&mut instrumental, &part.notes);
        }
        Self {
            melody,
            instrumental,
            chords,
            end: frame(end),
        }
    }

    pub fn render_melody(&self, offset: usize, out: &mut [f32]) {
        Self::render_notes(&self.melody, offset, out, |phase| {
            0.75 * phase.sin()
                + 0.54 * (2. * phase).sin()
                + 0.32 * (3. * phase).sin()
                + 0.21 * (4. * phase).sin()
                + 0.13 * (5. * phase).sin()
        });
    }

    pub fn render_instrumental(&self, offset: usize, out: &mut [f32]) {
        Self::render_notes(&self.instrumental, offset, out, |phase| {
            phase.sin() + 0.15 * (3. * phase).sin()
        });
    }

    fn render_notes(notes: &[Note], offset: usize, out: &mut [f32], waveform: impl Fn(f32) -> f32) {
        out.fill(0.);
        let frames = out.as_chunks_mut::<2>().0;
        let limit = offset + frames.len();
        for note in notes {
            let from = note.start.max(offset);
            let to = note.end.min(limit);
            if from >= to {
                continue;
            }
            for (i, pair) in frames[from - offset..to - offset].iter_mut().enumerate() {
                let t = (from + i - note.attack) as f32 / RATE as f32;
                let left = (note.release - from - i) as f32 / RATE as f32;
                let envelope = (t / 0.012).min(left / 0.025).min(1.);
                let phase = note.phase_at(from + i) as f32;
                let tone = 0.24 * envelope * waveform(phase);
                for v in pair {
                    *v += tone;
                }
            }
        }
    }

    pub fn render_chords(&self, offset: usize, out: &mut [f32]) {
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
        let notes = frequencies("x02220", 0);
        assert_eq!(notes.len(), 5);
        for (hz, expected) in notes.iter().zip([110., 164.81, 220., 277.18, 329.63]) {
            assert!((hz - expected).abs() < 0.01);
        }
    }

    #[test]
    fn transpose_shifts_every_synth_voice_without_retiming() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.chords = vec![(1, 1, "G".into())];
        song.notes = vec![(0.1, 0.5, 69).into()];
        song.instrumentals = vec![crate::song::Instrumental {
            name: "Lead".into(),
            notes: song.notes.clone(),
        }];
        let synth = Synth::new(&song, 0., 1., RATE as f64, -2);
        for note in [&synth.melody[0], &synth.instrumental[0]] {
            assert!((note.hz - 392.).abs() < 0.01);
            assert_eq!(note.start, RATE / 10);
        }
        assert!((synth.chords[0].notes[0] - 87.307).abs() < 0.01);
    }

    #[test]
    fn vocal_and_instrumental_guides_have_distinct_harmonics() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.notes = vec![(0., 0.5, 69).into()];
        song.instrumentals = vec![crate::song::Instrumental {
            name: "Lead".into(),
            notes: song.notes.clone(),
        }];
        let synth = Synth::new(&song, 0., 0.5, RATE as f64, 0);
        // Measure 44 full cycles of A4 after the attack, on the left channel.
        let start = RATE / 10;
        let mut out = vec![0.; start * 2];
        let check = |out: &[f32], expected: [f32; 5]| {
            for (i, weight) in expected.into_iter().enumerate() {
                let omega = std::f32::consts::TAU * 440. * (i + 1) as f32 / RATE as f32;
                let projection: f32 = out
                    .iter()
                    .step_by(2)
                    .enumerate()
                    .map(|(j, sample)| sample * (omega * j as f32).sin())
                    .sum();
                let amplitude = 2. * projection / start as f32;
                assert!((amplitude - 0.24 * weight).abs() < 0.0001);
            }
        };
        synth.render_melody(start, &mut out);
        check(&out, [0.75, 0.54, 0.32, 0.21, 0.13]);
        synth.render_instrumental(start, &mut out);
        check(&out, [1., 0., 0.15, 0., 0.]);
    }

    #[test]
    fn slides_keep_pitch_and_phase_across_holds_seeks_and_speed_changes() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.instrumentals = serde_json::from_str(
            r#"[{"name":"Lead","notes":[
            [0,2.5,57,[[0.25,1.25,69],[1.5,2.5,57]]]
        ]}]"#,
        )
        .unwrap();
        for speed in [0.5, 1., 1.25] {
            let rate = RATE as f64 / speed;
            let synth = Synth::new(&song, 0., 2.5, rate, 6);
            let notes = &synth.instrumental;
            for pair in notes.windows(2) {
                let left = &pair[0];
                let right = &pair[1];
                assert_eq!(left.release, right.release);
                assert_eq!(left.attack, right.attack);
                assert!((left.phase_at(left.end).sin() - right.phase.sin()).abs() < 1e-9);
            }
            // With a six-semitone transpose, both glides cross A4 halfway.
            for (i, mid) in [(1, 0.75), (3, 2.)] {
                let n = &notes[i];
                let frame = (mid * rate).round() as usize;
                let hz = (n.phase_at(frame + 1) - n.phase_at(frame - 1)) * RATE as f64
                    / (2. * std::f64::consts::TAU);
                assert!((hz - 440.).abs() < 0.02);
                let seek = Synth::new(&song, mid, mid + 0.25, rate, 6);
                let clipped = &seek.instrumental[0];
                assert!((clipped.hz - 440.).abs() < 0.01);
                assert_eq!(clipped.log_rate, n.log_rate);
                assert_eq!(clipped.end, (rate * 0.25).round() as usize);
            }
            let mut whole = vec![0.; (rate * 2.5).round() as usize * 2];
            synth.render_instrumental(0, &mut whole);
            for (i, expected) in whole.chunks(1024).enumerate() {
                let mut buf = [0.; 1024];
                synth.render_instrumental(i * 512, &mut buf[..expected.len()]);
                assert_eq!(&buf[..expected.len()], expected);
            }
        }
    }

    #[test]
    fn vocal_glides_load_and_seek_through_multiple_moves() {
        let mut chart: serde_json::Value =
            serde_json::from_str(include_str!("../sample_songs/old-dan-tucker.json")).unwrap();
        chart["notes"] = serde_json::json!([[1, 4, 57, [[1, 2, 69], [2, 3, 57]]]]);
        let path =
            std::env::temp_dir().join(format!("songpractice-vocal-{}.json", std::process::id()));
        std::fs::write(&path, chart.to_string()).unwrap();
        let loaded = Song::load(&path);
        std::fs::remove_file(path).unwrap();
        let song = loaded.unwrap();
        let synth = Synth::new(&song, 2.5, 4., RATE as f64, 6);
        let [glide, hold] = synth.melody.as_slice() else {
            panic!("expected a glide and a hold")
        };
        assert!((glide.hz - 440.).abs() < 0.01);
        assert!(glide.log_rate < 0.);
        assert_eq!(glide.end, RATE / 2);
        assert_eq!(glide.release, hold.release);
        assert_eq!(glide.attack, hold.attack);
    }

    #[test]
    fn touching_notes_with_matching_pitches_are_separate_attacks() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.instrumentals = serde_json::from_str(
            r#"[{"name":"Lead","notes":[[0,1,60,[[0,1,67]]],[1,2,67,[[1,2,60]]]]}]"#,
        )
        .unwrap();
        let synth = Synth::new(&song, 0., 2., RATE as f64, 0);
        let notes = &synth.instrumental;
        assert_eq!(notes.len(), 2);
        assert_eq!(notes[0].release, RATE);
        assert_eq!(notes[1].attack, RATE);
        assert_eq!(notes[1].phase, 0.);
    }

    #[test]
    fn instrumental_guide_seeks_independently_of_the_vocal_track() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.notes.clear();
        song.instrumentals.push(crate::song::Instrumental {
            name: "Lead".into(),
            notes: vec![(0.1, 0.5, 69).into()],
        });
        let synth = Synth::new(&song, 0.25, 0.75, RATE as f64, 0);
        let mut out = vec![0.; RATE];
        synth.render_instrumental(0, &mut out);
        assert!(out[..out.len() / 2].iter().any(|&x| x != 0.));
        assert!(out[out.len() / 2..].iter().all(|&x| x == 0.));
        synth.render_melody(0, &mut out);
        assert!(out.iter().all(|&x| x == 0.));
    }

    #[test]
    fn melody_follows_note_boundaries_and_keeps_pitch_at_practice_speeds() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.notes = vec![(0.1, 0.6, 69).into(), (0.8, 1.3, 57).into()];
        for speed in [0.4, 1., 1.25] {
            let rate = RATE as f64 / speed;
            let synth = Synth::new(&song, 0., 1., rate, 0);
            let mut samples = vec![0.; rate.round() as usize * 2];
            for (i, block) in samples.chunks_mut(2048).enumerate() {
                synth.render_melody(i * 1024, block);
            }
            let frame = |t: f64| (t * rate).round() as usize * 2;
            assert!(samples[..frame(0.1)].iter().all(|&s| s == 0.));
            assert!(samples[frame(0.6)..frame(0.8)].iter().all(|&s| s == 0.));
            for (on, off, hz) in [(0.1, 0.6, 440.), (0.8, 1., 220.)] {
                let note = &samples[frame(on)..frame(off)];
                let cycles = note.windows(2).filter(|s| s[0] <= 0. && s[1] > 0.).count();
                assert!((cycles as f64 - (off - on) * hz / speed).abs() <= 1.);
            }
            let seek = Synth::new(&song, 0.4, 0.5, rate, 0);
            let mut out = vec![0.; frame(0.2)];
            seek.render_melody(0, &mut out);
            assert!(out[..2048].iter().any(|s| s.abs() > 0.1));
            assert!(out[frame(0.1)..].iter().all(|&s| s == 0.));
        }
    }

    #[test]
    fn chart_timing_seeks_and_speed() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        // Exercise the silent lead-in before the first chord attack.
        for time in &mut song.grid {
            *time += 0.125;
        }
        song.shapes.insert("A".into(), "x02220".into());
        song.shapes.insert("E".into(), "022100".into());
        song.chords = vec![(1, 1, "A".into()), (1, 3, "E".into())];
        let mut reference = None;
        for speed in [1., 0.4, 1.25] {
            let rate = RATE as f64 / speed;
            let synth = Synth::new(&song, 0., song.bar(2), rate, 0);
            assert_eq!(synth.chords.len(), 3);
            for (chord, beat) in synth.chords.iter().zip([0, 2, 4]) {
                assert_eq!(chord.frame, (song.grid[beat] * rate).round() as usize);
            }
            let mut samples = vec![0.; 8192];
            let attack = synth.chords[0].frame;
            synth.render_chords(attack - 100, &mut samples);
            assert!(samples[..200].iter().all(|&v| v == 0.));
            assert!(samples.iter().any(|v| v.abs() > 0.1));
            assert!(samples == *reference.get_or_insert_with(|| samples.clone()));

            let seek = Synth::new(&song, song.grid[3] + 0.1, song.bar(1), rate, 0);
            assert_eq!(seek.chords.len(), 1);
            assert_eq!(seek.chords[0].frame, 0);
            assert_eq!(seek.chords[0].notes, frequencies("022100", 0));
            let mut split = vec![0.; 8192];
            for (i, block) in split.chunks_mut(2048).enumerate() {
                seek.render_chords(i * 1024, block);
            }
            synth.render_chords(synth.chords[1].frame, &mut samples);
            assert!(samples == split);
        }
    }
}
