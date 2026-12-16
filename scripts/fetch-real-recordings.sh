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
    attempt=1
    until yt-dlp --no-playlist --retries 5 --extractor-retries 3 \
        -f 'bestaudio[ext=m4a]/bestaudio' \
        -x --audio-format m4a \
        -o "$dest/$name.%(ext)s" \
        "$url"; do
        if [ "$attempt" -ge 3 ]; then
            echo "failed $name after $attempt attempts" >&2
            exit 1
        fi
        attempt=$((attempt + 1))
        echo "retrying $name (attempt $attempt)"
        sleep 3
    done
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
66-kill-bill|search:SZA Kill Bill official audio
67-save-your-tears|search:The Weeknd Save Your Tears official audio
68-paint-the-town-red|search:Doja Cat Paint The Town Red official video
69-bad-habit|search:Steve Lacy Bad Habit official video
70-titi-me-pregunto|search:Bad Bunny Titi Me Pregunto official video
71-provenza|search:Karol G Provenza official video
72-despecha|search:Rosalia Despecha official video
73-ella-baila-sola|search:Eslabon Armado Peso Pluma Ella Baila Sola official video
74-bzrp-53|search:Shakira Bizarrap Music Sessions 53 official video
75-snooze|search:SZA Snooze official audio
76-cuff-it|search:Beyonce CUFF IT official audio
77-unholy|search:Sam Smith Unholy official video
78-me-porto-bonito|search:Bad Bunny Me Porto Bonito official video
79-ojitos-lindos|search:Bad Bunny Ojitos Lindos official video
80-pepas|search:Farruko Pepas official video
81-todo-de-ti|search:Rauw Alejandro Todo de Ti official video
82-somebody-that-i-used-to-know|search:Gotye Somebody That I Used To Know official video
83-toxic|search:Britney Spears Toxic official video
84-cheap-thrills|search:Sia Cheap Thrills official video
85-all-i-want-for-christmas-is-you|search:Mariah Carey All I Want For Christmas Is You official audio
86-last-christmas|search:Wham Last Christmas official audio
87-rockin-around-the-christmas-tree|search:Brenda Lee Rockin Around The Christmas Tree official audio
88-jingle-bell-rock|search:Bobby Helms Jingle Bell Rock official audio
89-feliz-navidad|search:Jose Feliciano Feliz Navidad official audio
90-its-the-most-wonderful-time-of-the-year|search:Andy Williams It's The Most Wonderful Time Of The Year official audio
91-the-christmas-song|search:Nat King Cole The Christmas Song official audio
92-white-christmas|search:Bing Crosby White Christmas official audio
93-let-it-snow|search:Dean Martin Let It Snow official audio
94-its-beginning-to-look-a-lot-like-christmas|search:Michael Buble It's Beginning To Look A Lot Like Christmas official audio
95-happy-xmas-war-is-over|search:John Lennon Happy Xmas War Is Over official audio
96-do-they-know-its-christmas|search:Band Aid Do They Know It's Christmas official audio
97-wonderful-christmastime|search:Paul McCartney Wonderful Christmastime official audio
98-santa-tell-me|search:Ariana Grande Santa Tell Me official audio
99-underneath-the-tree|search:Kelly Clarkson Underneath The Tree official audio
100-holly-jolly-christmas|search:Michael Buble Holly Jolly Christmas official audio
101-silent-night|search:Mariah Carey Silent Night official audio
102-o-holy-night|search:Josh Groban O Holy Night official audio
103-joy-to-the-world|search:Mariah Carey Joy To The World official audio
104-hark-the-herald-angels-sing|search:Pentatonix Hark The Herald Angels Sing official audio
105-o-come-all-ye-faithful|search:Pentatonix O Come All Ye Faithful official audio
106-little-drummer-boy|search:Pentatonix Little Drummer Boy official audio
107-away-in-a-manger|search:Pentatonix Away In A Manger official audio
108-sleigh-ride|search:The Ronettes Sleigh Ride official audio
109-santa-claus-is-coming-to-town|search:Bruce Springsteen Santa Claus Is Comin To Town official audio
110-amazing-grace-my-chains-are-gone|search:Chris Tomlin Amazing Grace My Chains Are Gone official
111-how-great-thou-art|search:Carrie Underwood How Great Thou Art official
112-blessed-assurance|search:Alan Jackson Blessed Assurance official audio
113-it-is-well|search:Bethel Music It Is Well official
114-great-is-thy-faithfulness|search:Chris Rice Great Is Thy Faithfulness official
115-holy-holy-holy|search:Audrey Assad Holy Holy Holy official
116-come-thou-fount-of-every-blessing|search:Kings Kaleidoscope Come Thou Fount official
117-be-thou-my-vision|search:Audrey Assad Be Thou My Vision official
118-the-old-rugged-cross|search:Alan Jackson The Old Rugged Cross official
119-because-he-lives|search:Gaither Vocal Band Because He Lives official
120-ill-fly-away|search:Alison Krauss Gillian Welch I'll Fly Away official
121-swing-low-sweet-chariot|search:Mahalia Jackson Swing Low Sweet Chariot official audio
122-down-to-the-river-to-pray|search:Alison Krauss Down To The River To Pray official audio
123-precious-lord-take-my-hand|search:Elvis Presley Precious Lord Take My Hand official audio
124-his-eye-is-on-the-sparrow|search:Whitney Houston His Eye Is On The Sparrow official audio
125-victory-in-jesus|search:Alan Jackson Victory In Jesus official
126-in-the-garden|search:Alan Jackson In The Garden official
127-take-me-to-the-king|search:Tamela Mann Take Me To The King official audio
128-break-every-chain|search:Tasha Cobbs Break Every Chain official
129-never-would-have-made-it|search:Marvin Sapp Never Would Have Made It official
130-jireh|search:Maverick City Music Jireh official
131-graves-into-gardens|search:Elevation Worship Graves Into Gardens official
132-good-good-father|search:Chris Tomlin Good Good Father official
133-oceans|search:Hillsong United Oceans official
134-reckless-love|search:Bethel Music Reckless Love official
EOF

echo
echo "Run the benchmarks with:"
echo "  cargo test -p chordai-core --test real_world --test genres -- --ignored --nocapture"
