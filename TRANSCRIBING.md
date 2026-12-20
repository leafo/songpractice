# Adding a practice song from a recording

Work from the repository root. The user can simply say “Add ‘Title.mp3’ to Song Practice.” Carry out preparation, listening, transcription, editing and verification in the same session. The Python helper only prepares materials. The agent does the transcription.

## 1. Identify the exact performance

Look for the named recording in the working directory and its parent. If only one new track is present, use it. Resolve ambiguous versions with the user when necessary. For corrections, start from the existing JSON and listen around the reported cue. Keep the recording local.

Read the [v1 field definitions](README.md#song-format-v1) and inspect an example. [Honey](songs/honey.json) shows independent timing for three refrains. [The Weather](songs/weather.json) shows a vocal entrance on the first chord, mid-bar changes and a long instrumental ending.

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
- The current UI labels every key major, uses a constant quarter-note meter and places chord changes on whole beats. Flag incompatible arrangements explicitly. Avoid silently changing the key or inventing beats to make a song fit.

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
