# Song Practice

<img src="assets/icon@2x.png" width="64" height="64" alt="Song Practice icon">

A karaoke-style tool I'm making to practice guitar. It shows chords, lyrics, and vocal notes in sync with a recording.

Run `cargo run --locked` from the repository root.

## Adding songs

See the [transcription guide](TRANSCRIBING.md#song-format-v1) for the editable JSON format. In 6/8, set `beats_per_bar` to 6 and `beat_unit` to 8. The metronome and count-in follow the six eighth notes. Older charts default to quarter notes.

## Hotkeys

| Key | Action |
| --- | --- |
| Space | Play or pause |
| Shift+Space | Play or pause, with the count-in setting reversed for this start |
| Esc | Close the open menu or stop playback |
| Home | Return to the start of the song |
| ← / → | Previous or next bar |
| ↑ / ↓ | Raise or lower playback speed by 5 percentage points |
| L | Toggle looping |
| Ctrl+Space | Play from the start of the active loop |
| C | Toggle chords-only accompaniment |
| V | Toggle the vocal melody guide |
| M | Toggle the metronome |
| F | Toggle fullscreen |
| F1 | Toggle the help screen |
| F2 | Toggle the mixer |
