// The position shown on screen during playback. Frames reach the screen at even
// intervals even when the app starts drawing them at uneven times, so each frame
// moves by the average interval and is pulled toward the audio. The pull grows with
// the difference, because staying with the sound matters more than even steps.
use crate::audio::Clock;

// The part of a small difference from the audio that each frame corrects.
const CORRECTION: f64 = 0.05;
// The added part when the difference reaches MAX_LAG.
const STRONG_CORRECTION: f64 = 0.4;
// Seconds the screen may be behind the audio before it jumps forward.
const MAX_LAG: f64 = 0.06;
// Seconds to keep scrolling without an update from the audio thread.
const MAX_SILENCE: f64 = 0.03;
// Longer frames are interruptions and don't count toward the average.
const LONGEST_FRAME: f64 = 0.1;
const AVERAGED_FRAMES: f64 = 60.;

#[derive(Default)]
pub struct Playhead {
    // The average time between frames, kept from one play to the next.
    interval: f64,
    measured: f64,
    run: Option<Run>,
}

// Positions are seconds in the song, less any time left in the count-in.
struct Run {
    // Where the song begins after the count-in. None once it has begun, because a
    // loop can return to an earlier position.
    start: Option<f64>,
    // The last position from the audio thread, and an estimate of it now.
    reported: f64,
    audio: f64,
    // Time since that report.
    silence: f64,
    shown: f64,
}

fn position(clock: Clock) -> f64 {
    clock.t - clock.remaining
}

impl Playhead {
    pub fn stop(&mut self) {
        self.run = None;
    }

    // Returns the clock to draw, or None before the first audio update. `elapsed`
    // is the time since the previous frame, in seconds.
    pub fn frame(&mut self, audio: Option<Clock>, speed: f64, elapsed: f64) -> Option<Clock> {
        let Some(run) = &mut self.run else {
            let clock = audio?;
            let position = position(clock);
            self.run = Some(Run {
                start: (clock.remaining > 0.).then_some(clock.t),
                reported: position,
                audio: position,
                silence: 0.,
                shown: position,
            });
            return Some(clock);
        };
        if elapsed < LONGEST_FRAME {
            self.measured = (self.measured + 1.).min(AVERAGED_FRAMES);
            self.interval += (elapsed - self.interval) / self.measured;
        }
        let mut looped = false;
        if let Some(clock) = audio {
            let position = position(clock);
            // Only the return to the start of a loop moves the audio back.
            looped = position < run.reported - 0.001;
            run.reported = position;
            run.audio = position;
            run.silence = 0.;
        } else {
            run.silence += elapsed;
            run.audio = run.reported + run.silence.min(MAX_SILENCE) * speed;
        }
        let next = run.shown + self.interval * speed;
        let error = run.audio - next;
        let lag = error / speed / MAX_LAG;
        run.shown = if looped || lag > 1. {
            run.audio
        } else {
            let pull = (CORRECTION + STRONG_CORRECTION * lag * lag).min(1.);
            // When the audio stalls, wait for it.
            (next + error * pull).max(run.shown)
        };
        run.start = run.start.filter(|&start| run.shown < start);
        Some(Clock {
            t: run.start.unwrap_or(run.shown),
            remaining: run.start.map_or(0., |start| start - run.shown),
            done: false,
        })
    }

    // How far the audio is ahead of the screen, in seconds of the song.
    pub fn audio_lead(&self) -> f64 {
        self.run.as_ref().map_or(0., |run| run.audio - run.shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REFRESH: f64 = 1. / 60.;

    fn at(position: f64, start: f64) -> Clock {
        Clock {
            t: position.max(start),
            remaining: (start - position).max(0.),
            done: false,
        }
    }

    // Frames that start late and are followed by early ones, as in Crostini.
    fn start_time(frame: usize) -> f64 {
        let late = match frame % 40 {
            7 => 0.015,
            8 => 0.012,
            20 => 0.005,
            _ => 0.002 * (frame % 3) as f64,
        };
        frame as f64 * REFRESH + late
    }

    #[test]
    fn steps_are_even_when_frames_start_at_uneven_times() {
        for speed in [1., 0.5] {
            let mut playhead = Playhead::default();
            let mut previous = 0.;
            for i in 1..1200 {
                let elapsed = start_time(i) - start_time(i - 1);
                // The audio thread updates every 6 ms, and sometimes not at all.
                let audio = (start_time(i) / 0.006).floor() * 0.006 * speed;
                let audio = (i == 1 || i % 11 != 0).then(|| at(audio, 0.));
                let t = playhead.frame(audio, speed, elapsed).unwrap().t;
                if i > 120 {
                    let step = (t - previous) / speed;
                    assert!((step - REFRESH).abs() < 0.003, "{step} in frame {i}");
                    let offset = t / speed - i as f64 * REFRESH;
                    assert!(offset.abs() < 0.006, "{offset} in frame {i}");
                }
                previous = t;
            }
        }
    }

    #[test]
    fn follows_loops_at_once_and_lost_frames_gradually() {
        let mut playhead = Playhead::default();
        for i in 0..200 {
            playhead.frame(Some(at(10. + i as f64 * REFRESH, 5.)), 1., REFRESH);
        }
        let clock = playhead.frame(Some(at(4., 4.)), 1., REFRESH).unwrap();
        assert!((position(clock) - 4.).abs() < 1e-9);
        // One refresh without a frame.
        let mut audio = 4. + REFRESH;
        for i in 0..120 {
            audio += REFRESH;
            let clock = playhead.frame(Some(at(audio, 4.)), 1., REFRESH).unwrap();
            let error = audio - position(clock);
            assert!((0. ..=REFRESH).contains(&error), "{error}");
            assert!(i < 100 || error < 0.001, "{error}");
        }
    }

    // Plays (elapsed, audio) frames at full speed. Returns the largest step back,
    // step forward and distance from the reported audio, in seconds.
    fn play(frames: impl Iterator<Item = (f64, Option<f64>)>) -> (f64, f64, f64) {
        let mut playhead = Playhead::default();
        let mut previous = None;
        let (mut back, mut forward, mut distance) = (0f64, 0f64, 0f64);
        for (elapsed, audio) in frames {
            let clock = playhead.frame(audio.map(|t| at(t, 0.)), 1., elapsed);
            let shown = clock.unwrap().t;
            if let Some(previous) = previous {
                back = back.max(previous - shown);
                forward = forward.max(shown - previous);
            }
            if let Some(audio) = audio {
                distance = distance.max((shown - audio).abs());
            }
            previous = Some(shown);
        }
        (back, forward, distance)
    }

    #[test]
    fn waits_for_stalled_audio_without_moving_back() {
        let playing = |i: usize| i as f64 * REFRESH;
        let stalled = |i: usize| match i {
            0..300 => playing(i),
            300..480 => playing(300),
            _ => playing(i - 180),
        };
        let (back, forward, distance) = play((0..800).map(|i| (REFRESH, Some(stalled(i)))));
        assert_eq!(back, 0.);
        assert!(
            forward < MAX_LAG && distance < MAX_LAG,
            "{forward} {distance}"
        );
        // The audio thread sends nothing while it decodes a recording.
        let (back, forward, distance) =
            play((0..800).map(|i| (REFRESH, (!(300..480).contains(&i)).then(|| stalled(i)))));
        assert_eq!(back, 0.);
        assert!(
            forward < MAX_LAG && distance < MAX_LAG,
            "{forward} {distance}"
        );
    }

    #[test]
    fn stays_with_the_audio_when_the_frame_rate_changes() {
        for (before, after) in [(60., 30.), (30., 60.), (60., 144.), (144., 60.)] {
            let mut time = 0.;
            let frames = (0..1200).map(|i| {
                let elapsed = if i < 400 { 1. / before } else { 1. / after };
                time += elapsed;
                (elapsed, Some(time))
            });
            let (back, forward, distance) = play(frames);
            assert_eq!(back, 0.);
            assert!(forward < 0.05, "{before} to {after}: {forward}");
            assert!(distance < MAX_LAG, "{before} to {after}: {distance}");
        }
    }

    #[test]
    fn error_does_not_build_up_when_the_audio_clock_is_fast_or_slow() {
        for rate in [0.99, 1.01] {
            let frames = (0..36_000).map(|i| (REFRESH, Some(i as f64 * REFRESH * rate)));
            let (back, _, distance) = play(frames);
            assert_eq!(back, 0.);
            assert!(distance < 0.005, "{distance}");
        }
    }

    #[test]
    fn count_in_runs_into_the_song() {
        let mut playhead = Playhead::default();
        for i in 0..300 {
            let expected = 8. + i as f64 * REFRESH;
            let clock = playhead
                .frame(Some(at(expected, 10.)), 1., REFRESH)
                .unwrap();
            assert!((position(clock) - expected).abs() < 1e-6);
            assert!(clock.t >= 10. && (clock.remaining == 0. || clock.t == 10.));
        }
    }
}
