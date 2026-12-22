# Adding a practice song from a recording

Work from the repository root. The user can simply say “Add ‘Title.mp3’ to Song Practice.” Carry out preparation, listening, transcription, editing and verification in the same session. The Python helper only prepares materials. The agent does the transcription.

## 1. Identify the exact performance

Look for the named recording in the working directory and its parent. If only one new track is present, use it. Resolve ambiguous versions with the user when necessary. For corrections, start from the existing JSON and listen around the reported cue. Keep the recording local.

Read the [v1 field definitions](#song-format-v1) and inspect an example. [Honey](songs/honey.json) shows independent timing for three refrains. [The Weather](songs/weather.json) shows a vocal entrance on the first chord, mid-bar changes and a long instrumental ending.

For a new song, choose a short unique slug and run the following with Python 3, FFmpeg and ffprobe installed.

```sh
python3 tools/prepare_song.py "../Artist - Title.mp3" artist-title --clips
```

This measures decoded duration, resolves the relative audio path and writes `songs/artist-title.json.draft`. Incomplete files stay out of the player. Keep the original filename. The optional clips directory contains 20-second mono WAVs with two seconds of overlap. Each filename gives the source start in seconds. The first three are 00000, 00018 and 00036.

## 2. Listen and map the performance

- Send each WAV to the model as audio through the available local audio-input mechanism. Listen through the whole track, including the ending. If a clip is omitted, retry with a shorter window. If direct listening remains unavailable, describe the limitation and flag any unverified work.
- Mark section boundaries, pickups, pauses, vocal entrances and instrumental passages. Measure the first downbeat, count beats per bar and tap out the changing pulse. Check rhythm and bass attacks against the grid throughout. Waveforms, onset detection and spectra can help verify what you hear.
- Use original recording seconds throughout, including leading silence. The app adds the count-in. Preserve natural tempo drift by anchoring individual beats. Interpolate between close anchors, then check the result against the recording. Listen across transitions where a missed beat would shift every later bar.
- Identify the sounding key and chords by ear. Check bass movement against the upper notes, especially major versus minor thirds, passing tones and inversions. Use playable standard-tuning guitar shapes. State any significant simplifications, unusual tuning or capo assumptions.
- The current UI labels every key major, uses a constant meter and places chord changes on whole grid beats. For 6/8, set `beats_per_bar` to 6 and `beat_unit` to 8. Enter six eighth-note times per full bar and check for six count-in clicks. Flag incompatible arrangements explicitly. Avoid silently changing the key or inventing beats to make a song fit.

## 3. Encode the arrangement

Fill the draft directly or use a temporary script for repeated structures. Keep one event or bar per line where practical. Every event should be explicit in the final JSON.

- Give each bar its own list of beat times. Use one-based bar and beat numbers for sections and chords. Start both maps at bar one, with the first chord on beat one. Include every performed repeat and every instrumental section. A held chord needs one event.
- Write short natural lyric phrases. Record the onset of each word and one final release per line. Listen for consonants, rests and sustained syllables. Use empty lyric and note arrays for instrumental music.
- Trace the lead vocal in MIDI pitches. Check octaves against the voice, especially with doubled vocals or prominent guitar. A syllable may span several notes. A word can begin before its vowel reaches pitch. Keep the word and note timings independent.
- Recheck every repeated phrase against its own audio. Reuse patterns as a starting point only. In Honey, the original highlights advanced to “still” during “you’re” in all three refrains. Correcting only the start of the line would have left the later words early.

## 4. Verify and publish

Run the actual loader and decoder on the draft. It checks structure, timing order, shape references and duration within 50 ms. Passing these checks cannot establish musical accuracy.

```sh
chart=songs/artist-title.json.draft
cargo run --locked -- --check "$chart"
review=$(mktemp -d)
SDL_VIDEODRIVER=offscreen cargo run --locked -- --snapshot "$chart" "$review/phrase.png" 12.5
SDL_VIDEODRIVER=offscreen cargo run --locked -- --export "$chart" "$review/opening.mp4" 15
```

Choose real cue times for snapshots. Inspect the first entrance, dense lyrics, mid-bar changes, a late repeat and the ending. Listen to the exported opening and check that the four clicks in 4/4 lead naturally into the song. Export time includes the count-in. Snapshots use source seconds. On a desktop you can omit the offscreen driver setting.

For close calls, listen to a short cut starting at a proposed word onset. For example, this extracts the original half second beginning at 12.5 seconds and slows it to one second without lowering pitch.

```sh
ffmpeg -v error -ss 12.5 -i "../Artist - Title.mp3" -af 'atrim=duration=0.5,atempo=0.5' -ar 16000 -ac 1 "$review/word.wav"
```

Verify disputed words on both sides of each boundary. Check each section start, late-song sync and the final release. Fix the draft and repeat the checks. For a new song, publish only the finished JSON.

```sh
mv -n "$chart" songs/artist-title.json
cargo run --locked -- --check songs/artist-title.json
```

For a correction, update the existing chart and check all occurrences of the phrase. Leave unrelated files alone. Clean up the temporary review files and clips you created. Report the song path, key, meter, tempo range and any uncertain passages. Mention that the player reads new songs on restart. Make additional portable outputs when requested.

## Song format v1

Copy [honey.json](songs/honey.json) or [weather.json](songs/weather.json) into another file in `songs/`, edit it, then restart. Each file describes one arrangement. Times are seconds from the original audio start, excluding the generated count-in. Bar and beat numbers start at one.

| Field | Meaning |
| --- | --- |
| version | 1 |
| title, artist, key | Display names and major key root |
| audio | Path relative to the JSON file |
| duration | Recording length in seconds |
| beats_per_bar | Meter numerator, constant for the song |
| beat_unit | Optional meter denominator, 4 (default) or 8. Each grid entry represents one such note. |
| beats | One array of beat start times per bar. Only the last may be partial. The player interpolates between beats. |
| sections | Ordered pairs of first bar and section label, beginning at bar 1 |
| chords | Ordered triples of bar, beat and symbol, starting at bar 1 beat 1. Each lasts until the next change. |
| shapes | Chord symbol to six characters, low E through high E. Use x for muted, 0 for open, 1–9 for frets. |
| lyrics | Each line has a words array and a times array with one start per word plus the final release time. |
| notes | Triples of note start, release and MIDI pitch. Middle C is 60. Multiple notes can belong to a word. |

Edit the times of a word and its associated notes separately when correcting an entrance. For example, a consonant may precede the sung pitch. The included pitch guides are approximate.
