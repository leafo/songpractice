use anyhow::{Result, ensure};
use serde::Deserialize;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::OnceLock,
};

#[derive(Deserialize)]
pub struct Line {
    pub words: Vec<String>,
    pub times: Vec<f64>,
    #[serde(skip)]
    pub lane: usize,
}

impl Line {
    pub fn end(&self) -> f64 {
        *self.times.last().unwrap()
    }
}

fn assign_lyric_lanes(lines: &mut [Line]) -> Result<()> {
    let mut ends = [0.; 2];
    let mut previous_start = 0.;
    for line in lines {
        let start = line.times[0];
        ensure!(
            start >= previous_start,
            "Sort lyric lines by start time at {start}s"
        );
        previous_start = start;
        let Some(lane) = ends.iter().position(|&end| end <= start) else {
            anyhow::bail!("More than two simultaneous lyric lines at {start}s");
        };
        line.lane = lane;
        ends[lane] = line.end();
    }
    Ok(())
}
fn quarter_note() -> u8 {
    4
}

pub type TimedNote = (f64, f64, u8);

#[derive(Deserialize)]
pub struct Instrumental {
    pub name: String,
    pub notes: Vec<TimedNote>,
}

// Starts are sorted but releases can overlap. The running maximum lets us
// skip a finished prefix without losing long notes or overlapping vocals.
pub fn release_index(ends: impl Iterator<Item = f64>) -> Vec<f64> {
    let mut latest = 0.0_f64;
    ends.map(|end| {
        latest = latest.max(end);
        latest
    })
    .collect()
}

#[derive(Clone)]
pub struct PitchPassage {
    pub start: f64,
    pub end: f64,
    pub pitches: Vec<u8>,
}

impl PitchPassage {
    fn new(notes: &[TimedNote]) -> Self {
        let mut present = [false; 128];
        let mut end = 0_f64;
        for &(_, release, pitch) in notes {
            present[pitch as usize] = true;
            end = end.max(release);
        }
        Self {
            start: notes[0].0,
            end,
            pitches: (0..128u8).filter(|&m| present[m as usize]).collect(),
        }
    }

    // Match the renderer: used pitches occupy one row, gaps half a row.
    fn rows(pitches: &[u8]) -> f32 {
        let span = pitches[pitches.len() - 1] - pitches[0];
        (f32::from(span) + 1. + pitches.len() as f32) * 0.5
    }

    fn group(mut passages: Vec<Self>) -> Vec<Self> {
        // Keep the longest consecutive run that fits, including rests.
        // An unusually wide solo can still share its range with a subset.
        const TARGET_ROWS: f32 = 16.;
        passages.sort_by(|a, b| a.start.total_cmp(&b.start));
        let mut groups = Vec::<Self>::new();
        for part in passages {
            if let Some(last) = groups.last_mut() {
                let mut pitches = last.pitches.clone();
                pitches.extend_from_slice(&part.pitches);
                pitches.sort_unstable();
                pitches.dedup();
                if Self::rows(&pitches) <= TARGET_ROWS
                    || pitches.len() == last.pitches.len()
                    || pitches.len() == part.pitches.len()
                {
                    last.end = last.end.max(part.end);
                    last.pitches = pitches;
                    continue;
                }
            }
            groups.push(part);
        }
        groups
    }
}

pub struct Timeline {
    pub all_passages: Vec<PitchPassage>,
    pub instrumental_passages: Vec<PitchPassage>,
    pub two_lanes: bool,
    pub lead_overlaps_lyrics: bool,
    pub lyric_ends: Vec<f64>,
    pub note_ends: Vec<f64>,
    pub instrumental_ends: Vec<Vec<f64>>,
}

impl Timeline {
    fn new(song: &Song) -> Self {
        let instrumental_passages: Vec<_> = song
            .instrumentals
            .iter()
            .map(|part| PitchPassage::new(&part.notes))
            .collect();
        let note_ends = release_index(song.notes.iter().map(|n| n.1));
        // Keep short breaths inside a passage, even with overlapping releases.
        let mut all_passages = instrumental_passages.clone();
        let mut start = 0;
        for (i, &end) in note_ends.iter().enumerate() {
            if song.notes.get(i + 1).is_none_or(|next| next.0 - end >= 4.) {
                all_passages.push(PitchPassage::new(&song.notes[start..=i]));
                start = i + 1;
            }
        }
        let lyric_ends = release_index(song.lyrics.iter().map(Line::end));
        let instrumental_ends: Vec<_> = song
            .instrumentals
            .iter()
            .map(|part| release_index(part.notes.iter().map(|n| n.1)))
            .collect();
        let lead_overlaps_lyrics =
            song.instrumentals
                .iter()
                .zip(&instrumental_ends)
                .any(|(part, ends)| {
                    let first = lyric_ends.partition_point(|&end| end <= part.notes[0].0);
                    song.lyrics
                        .get(first)
                        .is_some_and(|line| line.times[0] < *ends.last().unwrap())
                });
        Self {
            all_passages: PitchPassage::group(all_passages),
            instrumental_passages: PitchPassage::group(instrumental_passages),
            two_lanes: song.lyrics.iter().any(|l| l.lane == 1),
            lead_overlaps_lyrics,
            lyric_ends,
            note_ends,
            instrumental_ends,
        }
    }
}

fn validate_notes(notes: &[TimedNote], duration: f64) -> Result<()> {
    ensure!(
        notes.windows(2).all(|p| p[0].0 <= p[1].0),
        "Sort notes by start time"
    );
    ensure!(
        notes
            .iter()
            .all(|&(a, z, m)| a >= 0. && a < z && z <= duration && m <= 127),
        "Invalid note time or pitch"
    );
    Ok(())
}

#[derive(Deserialize)]
pub struct Song {
    #[serde(skip)]
    pub path: PathBuf,
    version: u8,
    pub title: String,
    pub artist: String,
    pub audio: PathBuf,
    pub key: String,
    #[serde(default)]
    pub capo: usize,
    pub duration: f64,
    pub beats_per_bar: usize,
    #[serde(default = "quarter_note")]
    pub beat_unit: u8,
    pub shapes: HashMap<String, String>,
    pub sections: Vec<(usize, String)>,
    pub chords: Vec<(usize, usize, String)>,
    beats: Vec<Vec<f64>>,
    pub lyrics: Vec<Line>,
    pub notes: Vec<TimedNote>,
    #[serde(default)]
    pub instrumentals: Vec<Instrumental>,
    #[serde(skip)]
    pub grid: Vec<f64>,
    #[serde(skip)]
    timeline: OnceLock<Box<Timeline>>,
}
impl Song {
    pub fn load(path: &Path) -> Result<Self> {
        let mut s: Self = serde_json::from_slice(&std::fs::read(path)?)?;
        ensure!(
            !s.title.trim().is_empty() && !s.key.trim().is_empty(),
            "Missing title or key"
        );
        ensure!(
            s.capo <= crate::guitar::MAX_CAPO,
            "Capo must be between 0 and 12"
        );
        s.path = path.to_path_buf();
        s.audio = path.parent().unwrap().join(&s.audio);
        let b = s.beats_per_bar;
        ensure!(
            s.version == 1 && (2..=12).contains(&b) && matches!(s.beat_unit, 4 | 8),
            "Unsupported format or meter"
        );
        ensure!(
            !s.beats.is_empty()
                && s.beats
                    .iter()
                    .enumerate()
                    .all(|(i, v)| v.len() == b
                        || (i == s.beats.len() - 1 && (1..=b).contains(&v.len()))),
            "Invalid bar lengths"
        );
        s.grid = s.beats.concat();
        ensure!(
            s.grid.len() >= 2
                && s.grid[0] >= 0.
                && s.grid.windows(2).all(|p| p[1] > p[0])
                && s.duration > *s.grid.last().unwrap(),
            "Invalid beat times"
        );
        ensure!(
            s.sections.first().is_some_and(|a| a.0 == 1)
                && s.sections.windows(2).all(|p| p[0].0 < p[1].0)
                && s.sections.last().unwrap().0 <= s.beats.len(),
            "Invalid sections"
        );
        ensure!(
            s.chords.first().is_some_and(|a| (a.0, a.1) == (1, 1))
                && s.chords
                    .windows(2)
                    .all(|p| (p[0].0, p[0].1) < (p[1].0, p[1].1)),
            "Invalid chord order"
        );
        for (bar, k, name) in &s.chords {
            ensure!(
                (1..=s.beats.len()).contains(bar) && (1..=s.beats[*bar - 1].len()).contains(k),
                "Unknown beat"
            );
            ensure!(
                s.shapes.contains_key(name),
                "Missing chord shape for {name}"
            );
        }
        // Additional chart shapes may be selected when the capo changes.
        for (name, shape) in &s.shapes {
            ensure!(
                shape.len() == 6 && shape.bytes().all(|x| x == b'x' || x.is_ascii_digit()),
                "Invalid shape {name}"
            );
        }
        for l in &s.lyrics {
            ensure!(
                !l.words.is_empty()
                    && l.times.len() == l.words.len() + 1
                    && l.times
                        .windows(2)
                        .all(|p| p[0] >= 0. && p[0] < p[1] && p[1] <= s.duration),
                "Invalid lyric {:?}",
                l.words
            )
        }
        assign_lyric_lanes(&mut s.lyrics)?;
        validate_notes(&s.notes, s.duration)?;
        for part in &s.instrumentals {
            ensure!(
                !part.name.trim().is_empty() && !part.notes.is_empty(),
                "Instrumental requires a name and notes"
            );
            validate_notes(&part.notes, s.duration)?;
        }
        Ok(s)
    }
    // Beats without any music, for calibrating the audio delay.
    pub fn metronome(beat: f64, count: usize) -> Self {
        let grid: Vec<_> = (0..count).map(|i| i as f64 * beat).collect();
        Self {
            path: PathBuf::new(),
            version: 1,
            title: String::new(),
            artist: String::new(),
            audio: PathBuf::new(),
            key: "C".into(),
            capo: 0,
            duration: count as f64 * beat,
            beats_per_bar: 4,
            beat_unit: quarter_note(),
            shapes: [("N.C.".into(), "xxxxxx".into())].into(),
            sections: vec![(1, String::new())],
            chords: vec![(1, 1, "N.C.".into())],
            beats: grid.chunks(4).map(<[f64]>::to_vec).collect(),
            lyrics: vec![],
            notes: vec![],
            instrumentals: vec![],
            grid,
            timeline: OnceLock::new(),
        }
    }
    // Built on first use, for charts opened in Practice or rendered to video.
    // The song's lyrics and notes must not change after this is called.
    pub fn timeline(&self) -> &Timeline {
        self.timeline.get_or_init(|| Box::new(Timeline::new(self)))
    }

    pub fn active_instrumental(&self, t: f64) -> Option<&Instrumental> {
        self.instrumentals
            .iter()
            .zip(&self.timeline().instrumental_ends)
            .find(|(part, ends)| part.notes[0].0 <= t && t < *ends.last().unwrap())
            .map(|(part, _)| part)
    }

    pub fn instrumental_notes(&self) -> impl Iterator<Item = &TimedNote> {
        self.instrumentals.iter().flat_map(|part| &part.notes)
    }
    pub fn time(&self, beat: f64) -> f64 {
        let i = (beat.floor() as usize).min(self.grid.len() - 2);
        self.grid[i] + (beat - i as f64) * (self.grid[i + 1] - self.grid[i])
    }
    pub fn beat(&self, t: f64) -> f64 {
        let i = self
            .grid
            .partition_point(|&x| x <= t)
            .saturating_sub(1)
            .min(self.grid.len() - 2);
        i as f64 + (t - self.grid[i]) / (self.grid[i + 1] - self.grid[i])
    }
    pub fn bar(&self, n: usize) -> f64 {
        if n == 0 {
            0.
        } else {
            self.grid
                .get(n * self.beats_per_bar)
                .copied()
                .unwrap_or(self.duration)
        }
    }
    pub fn bars(&self) -> usize {
        self.grid.len().div_ceil(self.beats_per_bar)
    }
    pub fn section(&self, t: f64) -> usize {
        self.sections
            .partition_point(|&(b, _)| self.bar(b - 1) <= t)
            .saturating_sub(1)
    }
    pub fn chord(&self, i: usize) -> f64 {
        let (b, k, _) = self.chords[i];
        ((b - 1) * self.beats_per_bar + k - 1) as f64
    }
    pub fn lead(&self, t: f64) -> f64 {
        if t == 0. {
            // Whole beats before the downbeat are already in the recording.
            // Delay clicks only by the fractional beat so the last click fits.
            self.grid[0].rem_euclid(self.count(0.) / self.beats_per_bar as f64)
        } else {
            0.
        }
    }
    pub fn count(&self, at: f64) -> f64 {
        let k = self.beat(at).round().max(0.);
        (self.time(k + 1.) - self.time(k)) * self.beats_per_bar as f64
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_in_with_long_intro() {
        let mut song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        let period = song.time(1.) - song.time(0.);
        let lead = song.lead(0.);
        for time in &mut song.grid {
            *time += 2. * period;
        }
        assert!((song.lead(0.) - lead).abs() < 1e-8);
        assert_eq!(song.lead(song.time(1.)), 0.);
    }

    #[test]
    fn eighth_note_meter() {
        let path =
            std::env::temp_dir().join(format!("songpractice-meter-{}.json", std::process::id()));
        std::fs::write(
            &path,
            r#"{
            "version":1,"title":"Meter test","artist":"","key":"G","duration":3.0,
            "audio":"unused","beats_per_bar":6,"beat_unit":8,
            "shapes":{"N.C.":"xxxxxx"},"sections":[[1,"Intro"]],"chords":[[1,1,"N.C."]],
            "beats":[[0,0.25,0.5,0.76,1.01,1.27],[1.52,1.77,2,2.26,2.5,2.75]],
            "lyrics":[],"notes":[]
        }"#,
        )
        .unwrap();
        let song = Song::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!((song.beats_per_bar, song.beat_unit), (6, 8));
        assert_eq!(song.count(0.), 1.5);
        assert_eq!(song.bar(1), song.time(6.));
        check_grid(&song);
    }

    #[test]
    fn lyric_lanes_reuse_released_rows_and_reject_three_voices() {
        let mut lines = Song::load(Path::new("sample_songs/old-dan-tucker.json"))
            .unwrap()
            .lyrics;
        lines.truncate(4);
        for (line, times) in lines
            .iter_mut()
            .zip([[1., 5.], [1., 3.], [3., 6.], [5., 7.]])
        {
            line.words.truncate(1);
            line.times = times.to_vec();
        }
        assign_lyric_lanes(&mut lines).unwrap();
        assert_eq!(
            lines.iter().map(|l| l.lane).collect::<Vec<_>>(),
            [0, 1, 1, 0]
        );
        lines[2].times[0] = 2.9;
        assert!(assign_lyric_lanes(&mut lines).is_err());
        lines[2].times[0] = 3.;
        lines.swap(2, 3);
        assert!(assign_lyric_lanes(&mut lines).is_err());
    }

    #[test]
    fn timeline_keeps_sustained_notes_and_separate_instrumental_rows() {
        let mut song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        song.notes = vec![(0., 4., 60), (1., 2., 64), (3., 6., 60)];
        song.lyrics = vec![
            Line {
                words: vec!["one".into()],
                times: vec![1., 4.],
                lane: 0,
            },
            Line {
                words: vec!["two".into()],
                times: vec![2., 3.],
                lane: 1,
            },
        ];
        song.instrumentals = vec![Instrumental {
            name: "Lead".into(),
            notes: vec![(3.5, 5., 67), (4., 4.25, 72)],
        }];
        let data = song.timeline();
        assert!(std::ptr::eq(data, song.timeline()));
        assert_eq!(data.note_ends, [4., 4., 6.]);
        assert_eq!(data.lyric_ends, [4., 4.]);
        assert_eq!(data.instrumental_passages[0].pitches, [67, 72]);
        assert_eq!(data.all_passages[0].pitches, [60, 64, 67, 72]);
        assert!(data.lead_overlaps_lyrics && data.two_lanes);
        assert!(song.active_instrumental(4.5).is_some());
    }

    #[test]
    fn instrumental_spans_rests_and_checks_note_bounds() {
        let part = Instrumental {
            name: "Lead".into(),
            notes: vec![(1., 1.5, 60), (2., 3., 62)],
        };
        assert!(validate_notes(&part.notes, 3.).is_ok());
        assert!(validate_notes(&part.notes, 2.99).is_err());
        let mut song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        song.instrumentals = vec![part];
        assert!(song.active_instrumental(0.99).is_none());
        assert!(song.active_instrumental(1.).is_some() && song.active_instrumental(1.75).is_some());
        assert!(song.active_instrumental(3.).is_none());
        assert!(validate_notes(&[(0., 1., 128)], 3.).is_err());
        assert!(validate_notes(&[(1., 2., 60), (0., 1., 60)], 3.).is_err());
    }

    #[test]
    fn sample_chart() {
        let song = Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        assert_eq!((song.beats_per_bar, song.beat_unit), (4, 4));
        check_grid(&song);
    }

    fn check_grid(s: &Song) {
        for i in -40..(s.grid.len() as i32 + 1) * 10 {
            let k = i as f64 / 10.;
            assert!((s.beat(s.time(k)) - k).abs() < 1e-8);
        }
        assert!((s.count(0.) - (s.bar(1) - s.grid[0])).abs() < 0.1);
    }
}
