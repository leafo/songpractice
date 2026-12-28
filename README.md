# Song Practice

<img src="assets/icon@2x.png" width="64" height="64" alt="Song Practice icon">

A karaoke-style tool I'm making to practice guitar. It shows chords, lyrics,
and vocal notes in sync with a recording. It also supports exporting a song's
playback to video file so you can easily share karaoke/practice sessions.

Requires FFmpeg, run `cargo run` from repository root to start.

By default the player loads `songs/` for chart files, but if it's not available
the `sample_songs/` directory is used (which is provided in this repo). To
use another directory, run `cargo run -- --library <directory>`.

Video exports use the current key, capo, practice aids, and mixer channels,
including the count-in. Exports always play at normal speed and ignore master
volume and mute.

## Installing on a Chromebook

Releases include an arm64 package for the Chromebook Linux environment, running
Debian 12 (bookworm) or newer. Download the `.deb` in the Linux environment and
install it:

```sh
sudo apt update
sudo apt install ./songpractice_*_arm64.deb
```

Put your charts and recordings in `~/songs`, then open Song Practice from the
launcher. Video exports are saved to `~/exports`.

Pushing a tag such as `v0.1.0` builds the package and publishes the release. The
tag must match the version in `Cargo.toml`. To build a package without a release,
run the "Debian package" workflow by hand and download its artifact.

## Running on the RG DS Plus/BananaOS (Experimental)


Building it needs `aarch64-linux-gnu-gcc`, the `aarch64-unknown-linux-gnu` Rust
target, `rsvg-convert`, FFmpeg and SSH access to the device:

```sh
export HANDHELD=root@<ip>
make handheld-sysroot                     # copy the libraries to link against, once
make handheld-deploy                      # build and install on the Apps shelf
make handheld-songs SONGS='songs/*.json'  # convert and copy songs
```

After the first install, return to the menu's home screen so it finds the app.
The interface is on the bottom touchscreen. Recordings are converted to WAV,
because the device has no FFmpeg. Video export is disabled.

For development, `/data/home/songpractice/dev.sh` on the device can set
`ARGS="--timing"` and export `SONGPRACTICE_SCREENSHOT` with the path of a PPM file
to save. The log is `/data/store/apps/songpractice/songpractice.log`.

## Checking charts and playback

```sh
cargo run -- --check sample_songs/*.json
SDL_AUDIODRIVER=dummy cargo test -- --include-ignored
```

## Matching the display to the sound

Some audio devices play sound noticeably late, such as Bluetooth speakers and the
Chromebook Linux environment. Choose **Calibrate audio delay** in the ••• menu and
tap along to measure the delay, or set **Audio delay** there by hand. Calibrate
again after switching between speakers and Bluetooth. The setting is saved in `~/.config/songpractice/settings.json`. It doesn't change the
sound or video exports.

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

## Debug flags

* `--timing` to print a report in the terminal each time playback stops to help with diagnosing frame timing issues on lower spec devices
