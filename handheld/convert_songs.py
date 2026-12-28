#!/usr/bin/env python3
"""Copies charts for the handheld, with recordings the app can read without FFmpeg.

    handheld/convert_songs.py OUTPUT SONG.json [SONG.json ...]

Each recording becomes 44.1 kHz 16-bit stereo WAV, and its chart names the new file.
Recordings that are already up to date are not converted again. Prints the path of
each chart and recording in OUTPUT, separated by null characters.
"""
import json
import subprocess
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def convert(chart, output):
    song = json.loads(chart.read_text())
    source = chart.parent / song["audio"]
    target = output / f"{chart.stem}.wav"
    if not target.exists() or target.stat().st_mtime < source.stat().st_mtime:
        partial = target.with_suffix(".part")
        command = ["ffmpeg", "-nostdin", "-v", "error", "-y", "-i", str(source), "-vn",
                   "-ac", "2", "-ar", "44100", "-c:a", "pcm_s16le", "-f", "wav", str(partial)]
        subprocess.run(command, check=True)
        partial.replace(target)
    song["audio"] = target.name
    copy = output / chart.name
    copy.write_text(json.dumps(song, ensure_ascii=False))
    return f"{copy}\0{target}\0"


if len(sys.argv) < 3:
    sys.exit(__doc__)
output = Path(sys.argv[1])
output.mkdir(parents=True, exist_ok=True)
with ThreadPoolExecutor(4) as pool:
    print(*pool.map(lambda chart: convert(Path(chart), output), sys.argv[2:]), sep="", end="")
