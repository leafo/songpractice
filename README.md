# Song Practice

Play guitar and sing along with a local recording. The gold playhead stays fixed while chord changes, melody notes and words approach from the right. The lower line previews the next phrase.

## Run

From the repository root, run `cargo run --locked`. The two JSON songs refer to the original MP3s one directory above the repository. You can edit the audio paths in the JSON if you move the recordings.

This first build targets Linux with Rust 2024 edition, SDL2 and Rubber Band 3 or newer (including linker libraries), FFmpeg with libx264 and AAC, and OpenGL 3.3. The interface uses egui through eframe and Glow. If installed, the player uses Lato Bold from the system TTF directory. Rubber Band is distributed under the GPL or a separate commercial license. See the [library website](https://breakfastquay.com/rubberband/) before distributing builds.

## Practice

Try **Refrain 3** in Honey I Sure Miss You. Choose **Loop section**, set speed to **75%**, and press **Space**. You get one bar of clicks before playing. The loop repeats directly. To practice only the last line, set the range to bars 83–86.

Start before the loop to hear the lead-in once, then repeat just the selected bars. Start after the loop to play through to the end of the song. Ctrl+Space takes you back to the loop from either side.

| Control | Action |
| --- | --- |
| Space | Play or pause. Disable Count-in for immediate starts. |
| Esc | Stop playback or count-in in place. Open menus and the shortcut reference close first. |
| Left / Right | Previous or next bar |
| Up / Down | Change speed by five percentage points, 40–125% |
| Home | Return to the start |
| Ctrl+Space or Ctrl+click Play/Pause | Play from the start of the active loop, honoring Count-in. |
| C | Toggle Chords only for singing practice. |
| V | Toggle the synthesized vocal melody. |
| M | Toggle the metronome during practice. It follows the chart’s beat times and accents the first beat of each bar. Count-in and video exports are independent. |
| L | Toggle looping of the inclusive bar range. Seeking keeps the loop enabled. |
| F | Toggle fullscreen |
| F1 | Show or hide keyboard shortcuts. Esc also closes the reference. |
| F2 | Open or close the practice mixer. Space plays or pauses while mixing. |
| Progress strip | Click or drag to seek. Marks show section boundaries. |
| Scrolling grid | Click to jump, or drag left to move forward and right to rewind. Playback pauses during a drag and resumes on release if it was playing. |
| Bars | Drag each number or click to type |
| Zoom | Change horizontal beat spacing |
| Export MP4 | Save the full arrangement at normal speed with count-in and chapters under `exports/` |

**Mixer (F2)** lets you blend the recording and synth chords, set separate metronome and count-in levels, and control the overall volume with Master. Check a source to hear it. Unchecking it keeps the slider setting. To practice singing, try the recording at 25% and synth chords at 75%. Lower Master if a loud combination distorts.

**Vocal melody (V)** plays a steady synth tone for each note in the pitch guide. It starts off. For singing practice, press C then V to hear the chords and melody together. Press V again to sing the line unaided. For melody alone, turn off Recording and Synth chords in the mixer. The guide follows the stored note timings, including rests and changes within a word.

**Chords only (C)** isolates the synth accompaniment. Press C again to restore the previous source selection. The synth plays the notes in each standard-tuning guitar diagram at chord changes and repeats held chords on the first beat of each bar. Vocal melody, Count-in and Metronome stay independent.

Adjustments apply live and carry across songs until you quit or choose **Reset mix**. Esc closes the mixer without stopping playback. MP4 exports still use the original recording and count-in.

When you play the recording, FFmpeg decodes it to stereo PCM on a worker thread. One decoded track stays in memory. Speed changes restart processing from the playback position and can produce a short interruption. The clock follows frames consumed from SDL's queue. Output-device and Bluetooth latency can still affect perceived sync.

## Add a recording

Put the recording beside the other MP3s and ask the agent in this repository to **“Add `Artist - Title.mp3` to Song Practice.”** [AGENTS.md](AGENTS.md) points to the [transcription workflow](TRANSCRIBING.md) for listening, mapping beats, aligning words and pitches, and checking the result. Restart the app to pick up new files.

For manual authoring, run `python3 tools/prepare_song.py "../Artist - Title.mp3" artist-title`. Fill in the musical fields in the generated draft, run `cargo run --locked -- --check songs/artist-title.json.draft`, then remove the `.draft` suffix. The helper needs FFmpeg and ffprobe. It extracts metadata and timing information. Transcription happens separately.

## Song format v1

Copy [honey.json](songs/honey.json) or [weather.json](songs/weather.json) into another file in `songs/`, edit it, then restart. Each file describes one arrangement. Times are seconds from the original audio start, excluding the generated count-in. Bar and beat numbers start at one.

| Field | Meaning |
| --- | --- |
| version | 1 |
| title, artist, key | Display names and major key root |
| audio | Path relative to the JSON file |
| duration | Recording length in seconds |
| beats_per_bar | Quarter notes per bar, constant for the song |
| beats | One array of beat start times per bar. Only the last may be partial. The player interpolates between beats. |
| sections | Ordered pairs of first bar and section label, beginning at bar 1 |
| chords | Ordered triples of bar, beat and symbol, starting at bar 1 beat 1. Each lasts until the next change. |
| shapes | Chord symbol to six characters, low E through high E. Use x for muted, 0 for open, 1–9 for frets. |
| lyrics | Each line has a words array and a times array with one start per word plus the final release time. |
| notes | Triples of note start, release and MIDI pitch. Middle C is 60. Multiple notes can belong to a word. |

Edit the times of a word and its associated notes separately when correcting an entrance. For example, a consonant may precede the sung pitch. The included pitch guides are approximate.

## Rendering and tests

The player and video exporter call the same drawing code. The CLI refuses to overwrite a file. A final optional number limits the video length in seconds including the count-in. For a snapshot it selects the position in the source recording.

```sh
cargo run --locked -- --export songs/honey.json honey.mp4
cargo run --locked -- --export songs/weather.json sample.mp4 15
cargo run --locked -- --snapshot songs/honey.json player.png 190.5

cargo test --locked
SDL_AUDIODRIVER=dummy cargo test --locked -- --include-ignored
```

The second test command also exercises both recordings, the audio queue, count-in, rate changes, looping and end of track. For headless rendering on Linux with Mesa, set `SDL_VIDEODRIVER=offscreen` before the export or snapshot command.
