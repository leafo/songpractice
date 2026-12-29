#!/usr/bin/env python3
"""Create a song chart draft and optional listening clips from a recording."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def probe(audio):
    result = subprocess.check_output([
        "ffprobe", "-v", "error", "-show_entries", "format_tags=artist,title",
        "-of", "json", str(audio)
    ])
    tags = json.loads(result).get("format", {}).get("tags", {})
    # Use the same decoder, channel count and sample rate as the practice player.
    with subprocess.Popen([
        "ffmpeg", "-nostdin", "-v", "error", "-xerror", "-i", str(audio),
        "-vn", "-ac", "2", "-ar", "44100", "-f", "f32le", "-"
    ], stdout=subprocess.PIPE) as proc:
        size = sum(map(len, iter(lambda: proc.stdout.read(262144), b"")))
        if proc.wait() or not size:
            raise SystemExit("Cannot decode audio")
    return {key.lower(): value for key, value in tags.items()}, size / (44100 * 8)


def clips(audio, duration):
    folder = Path(tempfile.mkdtemp(prefix="songpractice-"))
    print(f"Listening clips in {folder} (seconds from recording start)", flush=True)
    start = 0
    while start < duration:
        path = folder / f"{start:05d}.wav"
        subprocess.run([
            "ffmpeg", "-nostdin", "-v", "error", "-ss", str(start), "-i", str(audio),
            "-t", "20", "-ar", "16000", "-ac", "1", str(path)
        ], check=True)
        if start + 20 >= duration:
            break
        start += 18


def main():
    parser = argparse.ArgumentParser(
        description=__doc__,
        epilog="Enter lyric lines in start order. Up to two lines may overlap. "
               "Keep each line’s final release time even if the next line starts earlier. "
               "Use [start, end, pitch] for notes. For slides, use one event per pluck: "
               "[start, end, pitch, [[from, to, target], ...]]. All times are recording seconds.",
    )
    parser.add_argument("audio", type=Path)
    parser.add_argument("slug", nargs="?", help="override the chart name (defaults to the audio filename without its extension)")
    parser.add_argument("--capo", type=int, choices=range(13), default=0, help="default guitar capo fret (0 for off)")
    parser.add_argument("--clips", action="store_true", help="also write overlapping WAVs in a temporary directory")
    args = parser.parse_args()
    if args.slug is not None and not re.fullmatch(r"[a-zA-Z0-9_-]+", args.slug):
        parser.error("Invalid slug")
    audio = args.audio.resolve(strict=True)
    name = args.slug or args.audio.stem
    target = ROOT / "songs" / (name + ".json")
    target.parent.mkdir(exist_ok=True)
    draft = target.with_suffix(".json.draft")
    if target.exists() or draft.exists():
        parser.error(f"Song or draft already exists for {name}")
    tags, duration = probe(audio)
    song = dict(version=1, title=tags.get("title", audio.stem), artist=tags.get("artist", ""),
                audio=os.path.relpath(audio, target.parent), duration=duration,
                key="", capo=args.capo, beats_per_bar=None, beat_unit=4, shapes={}, sections=[], chords=[], beats=[],
                lyrics=[], notes=[], instrumentals=[])
    with draft.open("x", encoding="utf-8") as handle:
        json.dump(song, handle, ensure_ascii=False, indent=2)
        handle.write("\n")
    print(f"Draft {draft} ({duration:.3f} s)")
    if args.clips:
        clips(audio, duration)


if __name__ == "__main__":
    main()
