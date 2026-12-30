# Adding a practice song from a recording

## 1. Prepare the recording

Keep the recording local. If multiple takes match, confirm which one to use. For corrections, edit the existing chart and listen around the reported cue.

Before creating a chart, rename the incoming recording in `songs/` to `Artist - Title` (keeping its extension) and use the same base name for the chart.

The optional draft helper uses Python 3, FFmpeg and ffprobe to fill in metadata, decoded duration and the relative audio path.

```sh
python3 tools/prepare_song.py "songs/Artist - Title.mp3"
```

The player ignores the resulting `songs/Artist - Title.json.draft`. Add `--clips` for overlapping 20-second WAVs named by start time in seconds.

## 2. Transcribe by listening

Use pitch tracking, onset detection and other signal analysis as needed. Verify the results by listening. Trackers can follow a guitar, backing harmony or overtone instead of the voice.

Cover the entire recording, including every repeat and the ending. How you work through it is up to you.

### Timing and chords

- Beats follow the recording, including tempo drift and pauses. Make sure the first downbeat and any pickups are right, since everything else hangs off the grid.
- Use the sounding key and chords, with thirds and inversions that match the bass. Choose playable standard-tuning shapes.
- Leave the capo off unless the original arrangement is very difficult to play without one. Common barre chords alone don't warrant a capo.
- Enter a held chord once. For drum-only passages, use `N.C.` with the shape `xxxxxx` to silence the chord guide.
- The player labels keys as major and supports one meter per song with chord changes on whole beats. Flag any part of the arrangement that doesn't fit.

### Lyrics and vocal melody

- Group lyrics into short phrases. Match the words to each performed repeat. If a pickup starts before the previous phrase ends, keep the full release of the earlier phrase.
- Chart the melody the singer intends, as you would write it for another singer to learn. Use glides for deliberate continuous pitch changes and separate notes for distinct steps, even within a syllable. Simplify incidental scoops, vibrato and passing dips.
- Compare repeated phrases. Use the clearest performance to resolve uncertain notes while preserving deliberate variations.
- Carry the intended pitch through the vowel. Tiny notes followed by gaps make the guide hard to sing, but keep real breaths and quick syllables.
- Time notes independently of words because consonants can precede the sung pitch.
- If the user supplies notation or another melodic reference, use it to establish the melody. The recording may differ in key, octave, timing, phrasing or arrangement.

### Instrumentals

- Use `instrumentals` for playable leads in intros, instrumental breaks and outros. Assume the guitarist is singing during vocal phrases. Leave out busy riffs under the voice and allow time to return to chords before each vocal pickup.
- Give each passage a short name and chart its main notes in concert pitch. Distinguish new attacks from echoes.
- Use one event per pluck. Chart a slide only for a continuous glide, not separately picked notes, and time it from when the pitch starts moving until it reaches the target. All pitches in the event must be playable on one string.
- For a purely instrumental recording, leave `lyrics` and `notes` empty.

## 3. Verify the chart

Use the [v1 format](#song-format-v1), with one bar or event per line.

Listen to each synthesized guide on its own and against the recording throughout the song. Check that the vocal melody is recognizable and singable, and fix any pitch or timing errors.

These commands check the file and show how it looks and plays. `--check` only validates chart structure, timing order, chord shapes and decoded duration within 50 ms. It can't tell whether the transcription is right.

```sh
chart="songs/Artist - Title.json.draft"
cargo run -- --check "$chart"
review=$(mktemp -d)
SDL_VIDEODRIVER=offscreen cargo run -- --snapshot "$chart" "$review/phrase.png" 12.5
SDL_VIDEODRIVER=offscreen cargo run -- --export "$chart" "$review/opening.mp4" 15
```

Snapshots use recording time. Exports include the count-in. Look over a few snapshots, especially where lyrics are dense or overlap, and check that the count-in leads into the first downbeat.

To replay a passage at half speed without changing pitch:

```sh
ffmpeg -v error -ss 12.5 -i "songs/Artist - Title.mp3" -af 'atrim=duration=0.5,atempo=0.5' -ar 16000 -ac 1 "$review/word.wav"
```

If you used a draft, rename it and validate the finished chart.

```sh
mv -n "$chart" "songs/Artist - Title.json"
cargo run -- --check "songs/Artist - Title.json"
```

Restart the player to load the chart. Remove temporary clips and review files. Report the chart path, key, meter, tempo range, any simplifications, alternate tuning or capo assumptions, and any passages you couldn't hear or are still unsure about.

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
| notes | Vocal notes in start order. Use `[start, end, pitch]` or `[start, end, pitch, [[from, to, target], ...]]` for glides. Middle C is 60. Multiple notes can belong to a word. |
| instrumentals | Optional array of passages. Each has a nonempty `name` and a nonempty `notes` array in the same format as vocal notes. The name stays visible from the first attack through the last release, including rests. |

For vocal and instrumental glides, use absolute recording seconds and MIDI targets (0–127). Require `start <= from < to <= end`. Order moves by time without overlap. Each target must differ from the current pitch. Holds are implicit.

Use `--capo 2` when preparing a draft for fret 2. Keep the key, chord symbols, shapes and melody in concert pitch. For example, an A chord with capo 2 displays a G shape. Include the original A fingering for the synth. You can also supply a G fingering in `shapes` to override the built-in diagram. Check unusual chords and slash bass notes at the intended fret. If no suitable diagram fits, the player shows just the transposed symbol.
