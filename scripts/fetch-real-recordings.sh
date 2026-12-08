#!/usr/bin/env bash
# Fetch the real recordings used by the regression benchmarks.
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

while IFS='|' read -r name source; do
    [ -n "$name" ] || continue
    if [ -f "$dest/$name.m4a" ]; then
        echo "have $name"
        continue
    fi
    if [[ "$source" == search:* ]]; then
        url="ytsearch1:${source#search:}"
    else
        url="https://www.youtube.com/watch?v=$source"
    fi
    echo "fetching $name"
    yt-dlp --no-playlist \
        -f 'bestaudio[ext=m4a]/bestaudio' \
        -x --audio-format m4a \
        -o "$dest/$name.%(ext)s" \
        "$url"
done <<'EOF'
01-10000-reasons|XtwIT8JjddM
02-holy-forever|IkHgxKemCRk
03-goodness-of-god|IvSuGyJQ6oM
04-gratitude|dQdfs5S6jyA
05-great-are-you-lord|r7V2Ja7LzWg
06-worthy-of-it-all|uHqvw5NQ69M
07-build-my-life|FYMjO9mL0Tw
08-what-a-beautiful-name|nQWFzMvCfLE
09-king-of-kings|dQl4izxPeNU
10-way-maker|QM8jQHE5AAk
11-shape-of-you|search:Ed Sheeran Shape of You official audio
12-wonderwall|search:Oasis Wonderwall official audio
13-cruise|search:Florida Georgia Line Cruise official audio
14-fly-me-to-the-moon|search:Frank Sinatra Fly Me To The Moon official audio
15-lets-stay-together|search:Al Green Let's Stay Together official audio
16-three-little-birds|search:Bob Marley Three Little Birds official audio
17-wake-me-up|search:Avicii Wake Me Up official audio
18-stand-by-me|search:Ben E. King Stand By Me official audio
19-cant-help-falling-in-love|search:Elvis Presley Can't Help Falling In Love official audio
20-i-want-to-hold-your-hand|search:The Beatles I Want To Hold Your Hand Remastered 2015 official audio
21-my-girl|search:The Temptations My Girl 1964 official audio
22-what-a-wonderful-world|search:Louis Armstrong What A Wonderful World official audio
23-brown-eyed-girl|search:Van Morrison Brown Eyed Girl official audio
24-imagine|search:John Lennon Imagine official audio
25-aint-no-sunshine|search:Bill Withers Ain't No Sunshine official audio
26-knockin-on-heavens-door|search:Bob Dylan Knockin On Heaven's Door official audio
27-sweet-home-alabama|search:Lynyrd Skynyrd Sweet Home Alabama official audio
28-no-woman-no-cry|search:Bob Marley No Woman No Cry Natty Dread official audio
29-hotel-california|search:Eagles Hotel California official audio
30-every-breath-you-take|search:The Police Every Breath You Take official video
31-i-will-always-love-you|search:Whitney Houston I Will Always Love You official audio
32-tears-in-heaven|search:Eric Clapton Tears In Heaven official audio
33-hallelujah|search:Jeff Buckley Hallelujah Grace album official audio
34-rolling-in-the-deep|search:Adele Rolling In The Deep official audio
35-someone-like-you|search:Adele Someone Like You official video
36-counting-stars|search:OneRepublic Counting Stars official video
37-stay-with-me|search:Sam Smith Stay With Me official video
38-perfect|search:Ed Sheeran Perfect official video
39-blinding-lights|search:The Weeknd Blinding Lights official audio
40-flowers|search:Miley Cyrus Flowers official video
41-mr-brightside|search:The Killers Mr Brightside official video
42-yellow|search:Coldplay Yellow official video
43-since-u-been-gone|search:Kelly Clarkson Since U Been Gone official video
44-crazy|search:Gnarls Barkley Crazy official video
45-viva-la-vida|search:Coldplay Viva La Vida official video
46-im-yours|search:Jason Mraz I'm Yours official video
47-numb|search:Linkin Park Numb official video
48-hey-there-delilah|search:Plain White T's Hey There Delilah official video
49-levitating|search:Dua Lipa Levitating official video
50-drivers-license|search:Olivia Rodrigo drivers license official video
51-as-it-was|search:Harry Styles As It Was official video
52-anti-hero|search:Taylor Swift Anti-Hero official video
53-heat-waves|search:Glass Animals Heat Waves official video
54-good-4-u|search:Olivia Rodrigo good 4 u official video
55-birds-of-a-feather|search:Billie Eilish BIRDS OF A FEATHER official video
56-montero|search:Lil Nas X MONTERO Call Me By Your Name official video
57-industry-baby|search:Lil Nas X Jack Harlow INDUSTRY BABY official video
58-first-class|search:Jack Harlow First Class official video
59-not-like-us|search:Kendrick Lamar Not Like Us official audio
60-calm-down|search:Rema Calm Down official music video
61-essence|search:Wizkid Essence feat Tems official video
62-peru|search:Fireboy DML Peru official video
63-rush|search:Ayra Starr Rush official video
64-water|search:Tyla Water official music video
65-last-last|search:Burna Boy Last Last official music video
EOF

echo
echo "Run the benchmarks with:"
echo "  cargo test -p chordai-core --test real_world --test genres -- --ignored --nocapture"
