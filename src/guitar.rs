// The sounding key follows the pitch shift. Only guitar shapes follow the capo.
use crate::song::Song;
use std::collections::HashMap;

pub const MAX_CAPO: usize = 12;

pub struct Guitar {
    pub capo: usize,
    pub semitones: i8,
    pub sounding_key: String,
    pub shape_key: String,
    chords: HashMap<String, (String, Option<String>)>,
}

impl Guitar {
    pub fn new(song: &Song, capo: usize, semitones: i8) -> Self {
        let sounding_key = key_at(&song.key, semitones);
        let offset = semitones - capo as i8;
        let shape_key = key_at(&song.key, offset);
        let flats = prefers_flats(&shape_key);
        let chords = song
            .shapes
            .iter()
            .map(|(name, original)| {
                let label = transpose(name, offset, flats);
                let shape = if label == *name {
                    Some(original.clone())
                } else {
                    song.shapes
                        .get(&label)
                        .cloned()
                        .or_else(|| fingering(&label))
                        .or_else(|| move_shape(original, (-offset).rem_euclid(12) as usize))
                };
                (name.clone(), (label, shape))
            })
            .collect();
        Self {
            capo,
            semitones,
            sounding_key,
            shape_key,
            chords,
        }
    }

    pub fn chord(&self, name: &str) -> (&str, Option<&str>) {
        let (label, shape) = &self.chords[name];
        (label, shape.as_deref())
    }
}

// Separate the root from the quality without interpreting extensions like 6/9.
fn root(symbol: &str) -> Option<(usize, &str)> {
    let pitch = match symbol.as_bytes().first()? {
        b'C' => 0,
        b'D' => 2,
        b'E' => 4,
        b'F' => 5,
        b'G' => 7,
        b'A' => 9,
        b'B' => 11,
        _ => return None,
    };
    let rest = &symbol[1..];
    if let Some(rest) = rest.strip_prefix(['#', '♯']) {
        Some(((pitch + 1) % 12, rest))
    } else if let Some(rest) = rest.strip_prefix(['b', '♭']) {
        Some(((pitch + 11) % 12, rest))
    } else {
        Some((pitch, rest))
    }
}

pub fn in_major_key(pitch: usize, key: &str) -> bool {
    root(key)
        .is_none_or(|(tonic, _)| matches!((pitch + 12 - tonic) % 12, 0 | 2 | 4 | 5 | 7 | 9 | 11))
}

// Choose the nearest register, breaking a tritone tie downwards.
pub fn key_choices(key: &str) -> [(String, i8); 12] {
    let pitch = root(key).map_or(0, |(pitch, _)| pitch as i8);
    std::array::from_fn(|i| {
        let shift = (i as i8 - pitch + 6).rem_euclid(12) - 6;
        (key_at(key, shift), shift)
    })
}

fn key_at(key: &str, semitones: i8) -> String {
    let name = transpose(key, semitones, true);
    if name == "Gb" && semitones % 12 != 0 {
        "F#".into()
    } else {
        name
    }
}

fn prefers_flats(key: &str) -> bool {
    key == "F" || key.contains('b')
}

fn note_name(pitch: i16, flats: bool) -> &'static str {
    const SHARPS: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    const FLATS: [&str; 12] = [
        "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
    ];
    let names = if flats { FLATS } else { SHARPS };
    names[pitch.rem_euclid(12) as usize]
}

pub fn pitch_name(pitch: i16, key: &str) -> &'static str {
    note_name(pitch, prefers_flats(key))
}

fn transpose(symbol: &str, semitones: i8, flats: bool) -> String {
    if semitones % 12 == 0 {
        return symbol.to_owned();
    }
    let Some((pitch, quality)) = root(symbol) else {
        return symbol.to_owned();
    };
    let note = |p: usize| note_name(p as i16 + i16::from(semitones), flats);
    if let Some((quality, bass)) = quality.rsplit_once('/')
        && let Some((bass, "")) = root(bass)
    {
        return format!("{}{quality}/{}", note(pitch), note(bass));
    }
    format!("{}{quality}", note(pitch))
}

// Common open and barre shapes indexed chromatically from C. Each fret is
// relative to the capo, in the same low-to-high string order as a chart.
fn fingering(symbol: &str) -> Option<String> {
    let (pitch, quality) = root(symbol)?;
    // Use a low E or A string root for movable forms.
    if matches!(quality, "5" | "sus2" | "sus4" | "sus") {
        let on_a = !(4..9).contains(&pitch);
        let (base, shape) = match (quality, on_a) {
            ("5", false) => (4, "022xxx"),
            ("5", true) => (9, "x022xx"),
            ("sus2", false) => (4, "xx2452"),
            ("sus2", true) => (9, "x02200"),
            (_, false) => (4, "022200"),
            (_, true) => (9, "x02230"),
        };
        return shift(shape, ((pitch + 12 - base) % 12) as i8);
    }
    let shapes = match quality {
        "" => [
            "x32010", "x46664", "xx0232", "x68886", "022100", "133211", "244322", "320003",
            "466544", "x02220", "x13331", "x24442",
        ],
        "m" => [
            "x35543", "x46654", "xx0231", "x68876", "022000", "133111", "244222", "355333",
            "466444", "x02210", "x13321", "x24432",
        ],
        "7" => [
            "x35353", "x46464", "xx0212", "x68686", "020100", "131211", "242322", "320001",
            "464544", "x02020", "x13131", "x24242",
        ],
        "m7" => [
            "x35343", "x46454", "xx0211", "x68676", "020000", "131111", "242222", "353333",
            "464444", "x02010", "x13121", "x24232",
        ],
        "maj7" => [
            "x32000", "x46564", "xx0222", "x68786", "021100", "xx3210", "xx4321", "320002",
            "xx6543", "x02120", "x13231", "x24342",
        ],
        _ => return None,
    };
    Some(shapes[pitch].to_owned())
}

// Preserve inversions and unusual voicings by moving every sounding string
// together. Never display an untransposed diagram for a transposed label.
fn move_shape(shape: &str, capo: usize) -> Option<String> {
    shift(shape, -(capo as i8)).or_else(|| shift(shape, 12 - capo as i8))
}

fn shift(shape: &str, offset: i8) -> Option<String> {
    let mut lowest = 10;
    let mut highest = 0;
    let moved: String = shape
        .bytes()
        .map(|f| {
            if f == b'x' {
                return Some('x');
            }
            let fret = (f - b'0') as i8 + offset;
            if !(0..=9).contains(&fret) {
                return None;
            }
            if fret > 0 {
                lowest = lowest.min(fret);
            }
            highest = highest.max(fret);
            Some(char::from(b'0' + fret as u8))
        })
        .collect::<Option<_>>()?;
    // The diagram has four fret rows.
    (highest - lowest < 4).then_some(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capo_two_uses_g_shapes_without_modifying_concert_chords() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.key = "A".into();
        for (name, shape) in [
            ("A", "x02220"),
            ("E", "022100"),
            ("F#m", "244222"),
            ("C#m", "x46654"),
            ("Bm", "x24432"),
        ] {
            song.shapes.insert(name.into(), shape.into());
        }
        let guitar = Guitar::new(&song, 2, 0);
        assert_eq!(guitar.shape_key, "G");
        for (name, label, shape) in [
            ("A", "G", "320003"),
            ("E", "D", "xx0232"),
            ("F#m", "Em", "022000"),
            ("C#m", "Bm", "x24432"),
            ("Bm", "Am", "x02210"),
            ("N.C.", "N.C.", "xxxxxx"),
        ] {
            assert_eq!(guitar.chord(name), (label, Some(shape)));
        }
        let down = Guitar::new(&song, 0, -2);
        assert_eq!(down.sounding_key, "G");
        assert_eq!(down.chord("A"), guitar.chord("A"));
        let both = Guitar::new(&song, 2, -2);
        assert_eq!(both.sounding_key, "G");
        assert_eq!(both.shape_key, "F");
        assert_eq!(both.chord("A").0, "F");
        assert_eq!(Guitar::new(&song, 2, 2).chord("A").0, "A");
        assert_eq!(Guitar::new(&song, 12, -12).chord("A").0, "A");
        assert_eq!(song.key, "A");
        assert_eq!(song.shapes["F#m"], "244222");
        assert_eq!(transpose("D/F#", -2, false), "C/E");
        assert_eq!(transpose("Cm7/Bb", -2, true), "Bbm7/Ab");
        assert_eq!(transpose("A6/9", -2, false), "G6/9");
        assert_eq!(transpose("Bb", 12, false), "Bb");
        assert_eq!(move_shape("x46654", 2).as_deref(), Some("x24432"));
        assert_eq!(move_shape("x03211", 2), None);
    }

    #[test]
    fn built_in_shapes_match_the_chord_tones() {
        for (quality, tones) in [
            ("", &[0, 4, 7][..]),
            ("m", &[0, 3, 7]),
            ("7", &[0, 4, 7, 10]),
            ("maj7", &[0, 4, 7, 11]),
            ("m7", &[0, 3, 7, 10]),
            ("5", &[0, 7]),
            ("sus2", &[0, 2, 7]),
            ("sus4", &[0, 5, 7]),
        ] {
            for (pitch, name) in [
                "C", "Db", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
            ]
            .iter()
            .enumerate()
            {
                let symbol = format!("{name}{quality}");
                let shape = fingering(&symbol).unwrap();
                let mut actual: Vec<_> = [4, 9, 2, 7, 11, 4]
                    .into_iter()
                    .zip(shape.bytes())
                    .filter(|&(_, f)| f != b'x')
                    .map(|(open, f)| (open + usize::from(f - b'0') + 12 - pitch) % 12)
                    .collect();
                assert_eq!(actual[0], 0, "bass of {symbol}");
                actual.sort_unstable();
                actual.dedup();
                assert_eq!(actual, tones, "{symbol} {shape}");
            }
        }
    }
}
