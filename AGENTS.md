# Song Practice

When the user asks to add a recording, create a practice song or correct an existing transcription, follow [TRANSCRIBING.md](TRANSCRIBING.md). The normal deliverable is an editable, validated song file in `songs/`. Use the actual recording as audio input. The user wants you to listen and make the musical decisions. Preserve the original audio and unrelated charts.

For format changes, keep the loader in `src/song.rs`, the README, the preparation helper and the transcription guide consistent. Use `cargo test --locked` for code changes. The optional transport test needs the recordings and a dummy audio device.
