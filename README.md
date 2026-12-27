# Song Practice

<img src="assets/icon@2x.png" width="64" height="64" alt="Song Practice icon">

A karaoke-style tool I'm making to practice guitar. It shows chords, lyrics, and vocal notes in sync with a recording.

Install FFmpeg and run `cargo run` from the repository root.

The player loads `songs/` if it contains a JSON chart and falls back to `sample_songs/` otherwise. To choose another directory, run `cargo run -- --library <directory>`.

Press **Tab** or choose **More → View → Perform** for a silent chord sheet. Read down each column, then across. Adjust text size, columns, and chord diagrams in the toolbar. Switching back to Practice leaves playback paused.

In **More**, click **Key** to pick the nearest version of a key, or drag **Transpose** up or down by up to 12 semitones. This shifts the recording, synth parts, and chord sheet while preserving tempo.

**Capo** changes guitar shapes independently. To take a song from A to G, set Transpose to −2. Use capo 0 for G shapes or capo 2 for F shapes. The app remembers both settings per song until you quit. **Reset to chart** restores the original key and capo.

**More → Export MP4** uses the current key, capo, practice aids, and mixer channels, including the count-in. Exports always play at normal speed and ignore master volume and mute.

## Adding songs

Follow the [transcription guide](TRANSCRIBING.md) to create a chart in `songs/`. Set `"capo": 2` for a default capo at fret 2, or omit it for no capo. Write chord symbols, vocal notes and instrumental parts at concert pitch. Restart the player to load the chart.

## Checking charts and playback

```sh
cargo run -- --check sample_songs/*.json
SDL_AUDIODRIVER=dummy cargo test -- --include-ignored
```

## Hotkeys

| Key | Action |
| --- | --- |
| Tab | Switch between Practice and Perform |
| Space / Page Down | Next page in Perform |
| Shift+Space / Page Up | Previous page in Perform |
| Space | Play or pause in Practice |
| Shift+Space | Play or pause, with the count-in setting reversed for this start |
| Esc | Close the open menu or stop playback |
| Home | Return to the start of the song or sheet |
| ← / → | Previous or next bar |
| ↑ / ↓ | Raise or lower playback speed by 5 percentage points |
| L | Toggle looping |
| Ctrl+Space | Play from the start of the active loop |
| C | Toggle chords-only accompaniment |
| V | Toggle the vocal melody guide |
| M | Toggle the audible metronome |
| B | Toggle the visual metronome |
| F | Toggle fullscreen |
| F1 | Toggle the help screen |
| F2 | Toggle the mixer |
| F3 | Toggle practice aids |
