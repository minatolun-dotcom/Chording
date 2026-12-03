#!/usr/bin/env bash
# Fetch the ten real recordings used by the regression benchmark.
#
# The audio is not checked in: it is copyrighted and large. Only use this for
# recordings you have the right to download.
#
# Usage: scripts/fetch-real-recordings.sh [destination]
# Default destination: crates/core/tests/data/real

set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${1:-$root/crates/core/tests/data/real}"

if ! command -v yt-dlp >/dev/null 2>&1; then
    echo "yt-dlp is required: https://github.com/yt-dlp/yt-dlp" >&2
    exit 1
fi
if ! command -v ffmpeg >/dev/null 2>&1; then
    echo "ffmpeg is required to extract the audio track" >&2
    exit 1
fi

mkdir -p "$dest"

while read -r name id; do
    [ -n "$name" ] || continue
    if [ -f "$dest/$name.m4a" ]; then
        echo "have $name"
        continue
    fi
    echo "fetching $name"
    yt-dlp --no-playlist \
        -f 'bestaudio[ext=m4a]/bestaudio' \
        -x --audio-format m4a \
        -o "$dest/$name.%(ext)s" \
        "https://www.youtube.com/watch?v=$id"
done <<'EOF'
01-10000-reasons XtwIT8JjddM
02-holy-forever IkHgxKemCRk
03-goodness-of-god IvSuGyJQ6oM
04-gratitude dQdfs5S6jyA
05-great-are-you-lord r7V2Ja7LzWg
06-worthy-of-it-all uHqvw5NQ69M
07-build-my-life FYMjO9mL0Tw
08-what-a-beautiful-name nQWFzMvCfLE
09-king-of-kings dQl4izxPeNU
10-way-maker QM8jQHE5AAk
EOF

echo
echo "Run the benchmark with:"
echo "  cargo test -p chordai-core --test real_world -- --ignored --nocapture"
