# Adding a practice song from a recording

## 1. Prepare the recording

Keep the recording local. If multiple takes match, confirm which one to use. For corrections, edit the existing chart and listen around the reported cue.

Before creating a chart, rename the incoming recording in `songs/` to `Artist - Title` (keeping its extension) and use the same base name for the chart.

The helper requires Python 3, FFmpeg and ffprobe.

```sh
python3 tools/prepare_song.py "songs/Artist - Title.mp3" --clips
```

The helper writes the decoded duration and relative audio path to `songs/Artist - Title.json.draft`. The player ignores drafts. With `--clips`, it also creates 20-second mono WAVs with two seconds of overlap, named by start time in seconds.

## 2. Listen and map the performance

- Listen to the entire recording, including the ending. Retry skipped clips with shorter windows and flag any passages you couldn't hear.
- Identify the lead vocal by ear before consulting automated pitch estimates. Listen directly to each phrase for the starting pitch, melodic contour and sustained notes.
- Mark the first downbeat, pickups, pauses, vocal entrances and instrumental breaks. Check the grid against drum and bass attacks throughout, especially across section changes. Anchor individual beats to preserve tempo drift.
- Identify the sounding key and chords by ear. Check thirds and inversions against the bass. Use playable standard-tuning shapes and mention any simplifications, alternate tuning or capo assumptions.
- Leave the capo off by default. Only set a capo if the original arrangement is very difficult to play without one. Common barre chords alone don't warrant a capo.
- The player labels keys as major and supports one meter per song with chord changes on whole beats. Flag any part of the arrangement that doesn't fit.

### Identify the intended vocal melody

Transcribe the melody the singer intends to sing, as you would write it for another singer to learn. Allow for imperfect intonation, scoops, slides and other expressive choices.

1. If the user supplies sheet music, notation or another melodic reference, use it to establish the intended melody. Check the recorded key, octave, timing, phrasing and arrangement for differences.
2. Trace each phrase by ear before assigning pitches. Listen for repeated notes, steps, skips, leaps and changes of register. Compare the size and direction of intervals in similar phrases, especially at phrase endings.
3. Establish the sounding key and identify which scale degrees recur in the clearest phrases. The melody may use a pentatonic scale, a full diatonic scale or a modal pattern. When a note is ambiguous, give more weight to the recurring intervals and pitches than to whether the note belongs to the underlying chord. Keep new scale degrees and chromatic notes when the melody supports them.
4. Draft one representative melody for each repeated section. Compare all performances of that section and use the clearest examples to resolve uncertain phrases. Adapt the result to each repeat's syllable count, phrasing and deliberate melodic variations.
5. Use pitch tracking and spectral analysis as supporting evidence for pitches, octaves and timing. Avoid rounding each measurement independently to the nearest semitone. If an estimate conflicts with what you hear, replay the passage at reduced speed without changing pitch. Check whether the tracker followed a guitar, backing harmony or overtone.
6. Listen for tiny notes followed by gaps within a sung phrase. Carry the intended pitch through the vowel, simplify passing dips and retain real breaths and quick syllables. Check that the guide sounds singable and the note lengths communicate the rhythm on screen.

## 3. Encode the arrangement

Use the [v1 format](#song-format-v1). Keep one bar or event per line.

- Include all repeats and instrumental sections. Enter a held chord once. For drum-only passages, use `N.C.` with the shape `xxxxxx` to silence the chord guide.
- Group lyrics into short phrases. Time each word and the final release of each line. Check every word against each performed repeat. If a pickup starts before the previous phrase ends, keep the full release of the earlier phrase. Check both highlights during the overlap and just after the release.
- Encode the lead vocal in `notes` using MIDI pitches. Keep the melody recognizable and singable. Preserve deliberate changes of pitch within a syllable, but simplify brief slides, vibrato and incidental ornaments. Time notes independently of words because consonants can precede the sung pitch.
- Use `instrumentals` for playable leads in intros, instrumental breaks and outros. Assume the guitarist is singing during vocal phrases. Leave out busy riffs under the voice and allow time to return to chords before each vocal pickup. Give each passage a short name and trace its main notes in concert pitch. Include repeats in instrumental passages, check the octave and distinguish new attacks from echoes. For a purely instrumental recording, leave `lyrics` and `notes` empty.
- For guitar slides, listen at reduced speed to distinguish a continuous glide from separately picked notes. Use one event per pluck. Time each slide from when the pitch starts moving until it reaches the target. Check that all pitches in the event are playable on one string.
- Check the note labels against the recording. In the mixer, enable Instrumental and mute the recording to audition the part alone.

## 4. Verify the chart

For songs with vocals, synthesize the charted `notes` and listen through every vocal passage, including repeats, twice.

1. Listen to the vocal guide on its own. Check that the melody sounds coherent, recognizable and singable.
2. Mix the guide with the original recording. Keep both the singer and guide clearly audible. Check for wrong pitches or octaves, extra notes, missed changes and early or late entrances and releases.

For the least certain phrases, audition plausible alternatives in context. Recheck unexpected scale degrees, intervals that sound too small, differences between repeats and notes that may come from the accompaniment. Compare each alternative with the clearest repeat and any supplied reference. Correct discrepancies and replay each edited phrase both ways.

`--check` validates chart structure, timing order, chord shapes and decoded duration within 50 ms.

```sh
chart="songs/Artist - Title.json.draft"
cargo run -- --check "$chart"
review=$(mktemp -d)
SDL_VIDEODRIVER=offscreen cargo run -- --snapshot "$chart" "$review/phrase.png" 12.5
SDL_VIDEODRIVER=offscreen cargo run -- --export "$chart" "$review/opening.mp4" 15
```

Snapshots use recording time. Inspect the first entrance, dense lyrics, mid-bar changes, a late repeat and the ending. Exports include the count-in. Listen for the transition from the clicks to the first downbeat.

To check a word boundary at half speed without changing pitch, adjust the start time in this command.

```sh
ffmpeg -v error -ss 12.5 -i "songs/Artist - Title.mp3" -af 'atrim=duration=0.5,atempo=0.5' -ar 16000 -ac 1 "$review/word.wav"
```

After correcting the timing, check both sides of each edited cue. For a new chart, rename the draft and validate it again.

```sh
mv -n "$chart" "songs/Artist - Title.json"
cargo run -- --check "songs/Artist - Title.json"
```

Restart the player to load the chart. Remove temporary clips and review files. Report the chart path, key, meter, tempo range and any uncertain passages.

## Song format v1

[Example chart](sample_songs/old-dan-tucker.json)

Times are seconds from the start of the recording, including leading silence and excluding the player's count-in. Bars and beats start at one. For 6/8, set `beats_per_bar` to 6 and `beat_unit` to 8. Each full bar has six eighth-note timestamps and the count-in has six clicks.

| Field | Meaning |
| --- | --- |
| version | 1 |
| title, artist, key | Display names and major key root |
| capo | Optional default guitar capo fret, 0–12. Omitted or 0 means off. |
| audio | Path relative to the JSON file |
| duration | Recording length in seconds |
| beats_per_bar | Meter numerator, constant for the song |
| beat_unit | Optional meter denominator, 4 (default) or 8. Each grid entry represents one such note. |
| beats | One array of beat start times per bar. Only the last may be partial. The player interpolates between beats. |
| sections | Ordered pairs of first bar and section label, beginning at bar 1 |
| chords | Ordered triples of bar, beat and symbol, starting at bar 1 beat 1. Each lasts until the next change. |
| shapes | Chord symbol to six characters, low E through high E. Use x for muted, 0 for open, 1–9 for frets. |
| lyrics | Each line has a words array and a times array with one start per word plus the final release time. Times within a line strictly increase. Sort lines by start time, with at most two active at once. A line ends at its release timestamp, so another line can start there and reuse the same row. |
| notes | Triples of note start, release and MIDI pitch. Middle C is 60. Multiple notes can belong to a word. |
| instrumentals | Optional array of passages. Each has a nonempty `name` and a nonempty `notes` array sorted by start time. Use `[start, end, pitch]` or `[start, end, pitch, [[from, to, target], ...]]`. The name stays visible from the first attack through the last release, including rests. |

For slides, use absolute recording seconds and MIDI targets (0–127). Require `start <= from < to <= end`. Order moves by time without overlap. Each target must differ from the current pitch. Holds are implicit.

Use `--capo 2` when preparing a draft for fret 2. Keep the key, chord symbols, shapes and melody in concert pitch. For example, an A chord with capo 2 displays a G shape. Include the original A fingering for the synth. You can also supply a G fingering in `shapes` to override the built-in diagram. Check unusual chords and slash bass notes at the intended fret. If no suitable diagram fits, the player shows just the transposed symbol.
