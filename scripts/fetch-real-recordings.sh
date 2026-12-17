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
135-love-me-tender|-9dtQzg7gDM
136-everyday|search:Buddy Holly Everyday official audio
137-peggy-sue|_qQzuvfvBdE
138-maybe-baby|IITcZ92w37I
139-do-you-love-me|l3zJZ2d4cis
140-i-only-want-to-be-with-you|CL7t22rypew
141-hold-me-tight|H42Ou13za30
142-please-please-me|czw8eqepir8
143-she-loves-you|nGbWU8S3vzs
144-this-boy|VhuU8KDLdO4
145-i-don-t-want-to-spoil-the-party|zqVDvLDLsjI
146-i-should-have-known-better|5en2JMLA8Z0
147-come-see-about-me|VYxJHYG5fqs
148-like-a-rolling-stone|IwOfCgkyEj0
149-california-girls|DR2lvcdKSdU
150-day-tripper|2IbPn5j2YKk
151-help|2Q_ZzBGPdqE
152-i-ve-just-seen-a-face|m8LbJfC0SYM
153-yesterday|fCV9oqtwyVA
154-she-said-she-said|NZOBWYHgZjw
155-gimme-some-lovin|-aqZmPInK3o
156-to-love-somebody|DWJWWHCFPbE
157-angel-of-the-morning|HTzGMEfbnAw
158-i-dig-rock-and-roll-music|iqY35SYsyfQ
159-baby-you-re-a-rich-man|i5m-sgtwFck
160-hello-goodbye|rblYSKz_VnI
161-i-am-the-walrus|t1Jm5epJr10
162-when-i-m-sixty-four|HCTunqv1Xt4
163-with-a-little-help-from-my-friends|0C58ttB2-Qg
164-the-happening|_VuxfQMsUK4
165-suspicious-minds|WrMGGouem3c
166-born-to-be-wild|search:Steppenwolf Born To Be Wild official audio
167-birthday|search:The Beatles Birthday official audio
168-glass-onion|mYgPrKg7iMs
169-julia|TZip_br_v3w
170-ob-la-di-ob-la-da|9x5WY_jmsko
171-piggies|RhY1x8CpWeI
172-revolution|BGLGzRXY5Bw
173-sexy-sadie|tSk5U4oHhu0
174-les-champs-elysees|1JhYYUWOBBs
175-communication-breakdown|2atkj_KWLl0
176-here-comes-the-sun|search:The Beatles Here Comes The Sun official audio
177-the-long-and-winding-road|fR4HjTH_fTM
178-it-s-too-late|VkKxmnrRVHo
179-hocus-pocus|GyxSvZOby54
180-won-t-get-fooled-again-csi|UDfAdHBtK_Q
181-starman|t365MuktYQs
182-perfect-day|9wxI4KK9ZYo
183-superstition|0CFuCYNx-1g
184-take-it-easy|5igDtWadYms
185-smoke-on-the-water|Q2FzZSBD5LE
186-daniel|UA78e27R_J4
187-goodbye-yellow-brick-road|wy709iNG6i8
188-let-s-get-it-on|tQj1kPmQXwE
189-lets-get-it-on|search:Marvin Gaye Lets get it on official audio
190-waterloo|Sj_9CiNkkn4
191-hooked-on-a-feeling|l6DepmNwbn8
192-soldier-of-fortune|AjIL2BemqBY
193-sundown|9F4aE5qz0SU
194-boogie-on-reggae-woman|xYqovSobZTc
195-don-t-fear-the-reaper|Dy4HA3vUv2c
196-sorry-seems-to-be-the-hardest-word|c3nScN89Klo
197-fooled-around-and-fell-in-love|JmKfP6DzzuU
198-go-your-own-way|oiosqtFLBBA
199-it-s-a-heartache|bEOl38y8Nj8
200-bat-out-of-hell|3QGMCSCFoKA
201-sultans-of-swing|h0ffIJ7ZO4U
202-mr-blue-sky|wuJIqmha2Hk
203-wheel-in-the-sky|MxGEVIvSFeY
204-the-model-das-model|GEnx9xS79Lc
205-roll-with-the-changes|jeHkaSH0Xw8
206-who-are-you|PNbBDrceCy8
207-don-t-bring-me-down|XIg8VQVvjtw
208-the-thin-ice|KGC7E3XYZ1M
209-goodbye-stranger|u8pVZ5hTGJQ
210-boys-don-t-cry|9GkVhgIeGJQ
211-the-winner-takes-it-all|92cwKCU8Z5c
212-woman-in-love|hQLGCX8D-1Y
213-it-s-still-rock-and-roll-to-me|5eAQa4MOGkE
214-call-me|StKVS0eI85I
215-holiday-in-cambodia|v0Uc6ZWDF3c
216-on-the-road-again|dBN86y30Ufc
217-1999|rblt2EtFfC4
218-making-love-out-of-nothing-at-all|ogoIxkPjRts
219-faithfully|OMD8hBsA-RI
220-separate-ways-worlds-apart|LatorN4P9aA
221-billie-jean|Zi_XLOBDo_Y
222-true|AR8D2yqgQ1U
223-wrapped-around-your-finger|svWINSRhQU0
224-big-in-japan|tl6u2NASUzU
225-forever-young|oNjQXmoxiQ8
226-the-longest-time|a_XgQhMPeEQ
227-caribbean-queen|uxX2gA18grk
228-dancing-in-the-dark|129kuDCQtHs
229-time-after-time|VdQY7BusJNU
230-careless-whisper|izGwDsrQ1eQ
231-easy-lover|Hr9GJUcP1-g
232-working-class-man|t3TPmPOrDEk
233-we-built-this-city|K1b8AhIsSYQ
234-how-will-i-know|m3-hY-hlhBg
235-the-way-it-is|GlRQjzltaMQ
236-only-in-my-dreams|4T1t5OFOYDU
237-heaven-is-a-place-on-earth|j2F4INQFjEI
238-seven-wonders|9b4F_ppjnKU
239-take-me-back|GCc3Qift_KY
240-i-wanna-dance-with-somebody|eH3giaIzONA
241-there-she-goes|CZXLLMbJdZ4
242-patience|ErvgV4P6Fzc
243-lambada|A_P4E5Joqso
244-you-got-it|QNAVrQ96mpA
245-lovesong|ks_qOI0lzho
246-enjoy-the-silence|aGSKrC7dGcY
247-epic|ZG_k5CSYKhg
248-freedom-90|diYAc7gB-0A
249-i-can-t-make-you-love-me|nW9Cu6GYqxo
250-everything-i-do-i-do-it-for-you|Y0pdQU87dc8
251-to-be-with-you|L6-uJLteKek
252-wind-of-change|n4RjJKxsamQ
253-fear-of-the-dark|p32b5nNq1zw
254-in-bloom|PbgKEjNBHqM
255-out-of-space|a4eav7dFvc8
256-no-rain|3qVPNONdF58
257-come-undone|Epj84QVw2rc
258-beautiful-girl|TLmQ2vxMbn0
259-again|qUHtwV8wkOU
260-will-you-be-there|search:Michael Jackson Will You Be There official audio
261-runaway-train|NRtvqT_wMeY
262-74-75|IGj24KHhMFw
263-a-girl-like-you|6oqJ0JpMj6I
264-basket-case|NUTGr5t3MoY
265-when-i-come-around|i8dh9gDzmz8
266-high-hopes|7jMlFXouPk8
267-my-name-is-jonas|qsXmTBTcHz8
268-hook|pdz5kCaCRFM
269-breakfast-at-tiffany-s|1ClCpfeIELw
270-roll-to-me|search:Del Amitri Roll to Me official audio
271-fake-plastic-trees|n5h0qHwNrHk
272-i-could-fall-in-love|XBCDvINm0Vo
273-any-man-of-mine|8N2k-gv6xNE
274-charmless-man|p1a_4CN4onA
275-spiderwebs|6ZktNItwexo
276-space-jam|gO3cFz53vs8
277-blow-up-the-outside-world|sC2GjXMk7i4
278-el-scorcho|okthJIVbi6g
279-the-good-life|gkroIXktjgE
280-sway|BZ2ZkM1kBo4
281-picture-of-you|ryCIAJRTwJg
282-superman|XvziPPpryv0
283-let-down|ZVgHPSyEIqk
284-ecuador|9cQlVww0zKo
285-truly-madly-deeply|WQnAxOQxQIU
286-the-flower-called-nowhere|48QJM1-2_oo
287-santeria|AEYN5w4T_aM
288-changes|eXvBjCO19QY
289-kelly-watch-the-stars|Rui0hzN-EFE
290-rollercoaster|dMnCaA9pVW0
291-because-we-want-to|D_XI_290cfw
292-believe|nZXRV4MezEw
293-god-must-have-spent-a-little-more-time-on-you|-fxh7jAJR8U
294-viva-forever|3wkuqRFXNvI
295-music-sounds-better-with-you|search:Stardust Music Sounds Better with You official audio
296-i-want-it-that-way|4fndeDfaWCg
297-what-s-my-age-again|K7l5ZeVVoCA
298-born-to-make-you-happy|Yy5cKX4jBkQ
299-genie-in-a-bottle|kIDWgqDBNXA
300-higher|J16lInLZRms
301-bailamos|5sye_VxmNZA
302-otherside|rn_YodiJO6k
303-no-scrubs|rmOd7z8Edrg
304-one-more-time|FGBhQbmPwH8
305-minority|cDBlqu6KF4k
306-slow-country|hqIWJeKA-HM
307-crawling|Gd9OhYroLN0
308-everywhere|HLCasyAh7ic
309-new-slang|zYwCmcB0XMw
310-hard-to-explain|BXkm6h6uq0k
311-complicated|5NPBIwQyPWE
312-lose-yourself|xFYQQPAOz7Y
313-flake|u3S6_NtxARY
314-dreaming-of-you|QXt723fN1ss
315-courtesy-of-the-red-white-and-blue-the-angry-american|ruNrdmjcNTc
316-white-flag|j-fWDrZSiZs
317-going-under|CdhqVtpR2ts
318-rock-your-body|TSVHoHyErBQ
319-time-is-running-out|O2IuJPh6h_A
320-forever-and-for-always|IpT-FW_G8-A
321-such-great-heights|search:The Postal Service Such Great Heights official audio
322-damaged|reG7Iu8seos
323-i-miss-you|s1tAYmMjLdY
324-accidentally-in-love|Yn8CZyqfex8
325-boulevard-of-broken-dreams|Soa3gO7tL-c
326-whatsername|ZyynCiqAGFE
327-she-will-be-loved|nIjVuRTm-dc
328-sunday-morning|S2Cti12XBw4
329-this-love|XPpTgCho5ZA
330-reptilia|b8-tXG8KrWs
331-wake-me-up-when-september-ends|pGhwBFYtn1s
332-you-re-beautiful|oofSnsGkops
333-dirty-little-secret|gPDcwjJ8pLg
334-this-ain-t-a-scene-it-s-an-arms-race|GNm5drtAQXs
335-the-sweet-escape|O0lf_fE3HwA
336-upside-down|dqUdI4AIDF0
337-all-good-things|4pBo-GL9SRg
338-stars-are-blind|search:Paris Hilton Stars Are Blind official audio
339-long-distance-call|owD3d1S0LFg
340-who-knew|NJWIbIe0N90
341-naive|jkaMiaRLgvY
342-girlfriend|Bg59q4puhmg
343-ticks|uy2CrktYn9g
344-gimme-more|elueA2rofoo
345-so-small|nEQj6RrQbgA
346-big-girls-don-t-cry|dH5MGZnEzdg
347-the-pretender|SBjQ9tuuTJQ
348-our-song|Jb2stN7kH28
349-teardrops-on-my-guitar|xKCek6_dB0M
350-untouched|uKqriTRYInY
351-realize|GlZxZ2n2zpw
352-the-promise|xPrZ4yAdj8I
353-i-kissed-a-girl|usvTbqTHwyw
354-just-dance|2Abk1jAONjw
355-come-on-get-higher|search:Matt Nathanson Come On Get Higher official audio
356-propane-nightmares|CGbM3AQJ8K4
357-1-2-3-4|m6pW_q1PvH0
358-disturbia|E1mU6h4Xdxc
359-the-man-who-can-t-be-moved|gS9o1FAszdk
360-check-yes-juliet-run-baby-run|5CUyWJ7UINM
361-halo|bnVUHWCynig
362-here-we-go-again|OMHHUsQRmvo
363-stamp-on-the-ground|JA2TPK0NeFI
364-whatcha-say|pBI3lc18k8Q
365-bad-romance|qrO4YZeyl0I
366-monster|xMTpHNNsRV0
367-little-lion-man|X7bHe--mp1g
368-girlfriend|rAk5zZ8MuaM
369-you-belong-with-me|VuNIsY6JdUw
370-i-need-a-dollar|nFZP8zQ5kzk
371-plans|jSUPaTF-wN8
372-grenade|SR6iYWJxHqs
373-you-and-your-heart|PeFJlk8eOhQ
374-california-gurls|F57P9C4SAW4
375-pretty-girl-rock|HtXOVKNazYU
376-pretty-girl-rock|GgI1HojeyDg
377-waiting-for-the-end|5qF_qbaWt3Q
378-raise-your-glass|XjVNlG5cZyQ
379-impossible|NWdrO4BoCu8
380-for-the-first-time|CPEBN2dVNUY
381-dj-got-us-fallin-in-love|C-dvTjK_07c
382-fade-into-darkness|t7WRkPbTjsk
383-wish-you-were-here|VT1-sitWRtY
384-you-make-me-feel|HpyZEzrDf4c
385-brighter-than-the-sun|KU5o6M7S5nQ
386-charlie-brown|zTFBJgnNgU4
387-without-you|jUe8uoKdHao
388-the-a-team|UAWcs5H-qgQ
389-government-hooker|o8uMXyxvbKA
390-heavy-metal-lover|lyN5157_Xos
391-you-and-i|X9YMU0WeBwU
392-pop-culture|B496Qv0CuOQ
393-what-makes-you-beautiful|QJO3ROT-A4E
394-mean|jYa1eI1hpDE
395-jump-into-the-fog|hpadYhXHgwA
396-girl-on-fire|J91ti_MpdHA
397-overtime|85ftfVUTzM4
398-want-u-back|LPgvNlrBfb0
399-carry-on|q7yCLn-O-Y0
400-amy|J6S_AUlvEHo
401-don-t-save-me|_dtIjyG9gTg
402-wide-awake|k0BWlvnBmIE
403-summertime-sadness|TdrL3QxjyVw
404-starships|SeIJmciN8mo
405-va-va-voom|3U72hzeBLOw
406-when-can-i-see-you-again|qM1YMeDsc-M
407-gangnam-style|search:PSY Gangnam Style official audio
408-after-light|t9z2SKcr7_c
409-all-too-well|9OQBDdNHmXo
410-ho-hey|zvCBSSwgtg4
411-the-man|HGy9i8vvCxk
412-addicted-to-you|Qc9c12q3mrc
413-hey-brother|6Cp6mKbRTQY
414-american-girl|-Uh6VZF0R5U
415-take-me-home|wvzfOyW0ZMo
416-with-love|2U0_015pzNI
417-instant-crush|search:Daft Punk Instant Crush official audio
418-dream-house|RWyVhIBmdGw
419-i-see-fire|2fngvQS_PmQ
420-only-teardrops-eurovision-2013-winner|k59E7T0H-Us
421-atemlos-durch-die-nacht|haECT-SerHk
422-bonfire-heart|g1j1qwQQ8-Q
423-roar|CevxZvSJLk8
424-unconditionally|XjwZAa2EjKA
425-enjoy-the-ride|97xnWVZYq_Q
426-ribs|b7pE8AG1jjE
427-team|f2JuxM-snGc
428-crash-my-party|1WEpLzsdEeY
429-it-s-a-beautiful-day|RglMIKG0GFw
430-we-can-t-stop|LrUvu1mlWco
431-stolen-dance|iX-QaNzd-0Y
432-blurred-lines|yyDUC1LUXSU
433-everything-is-embarrassing|search:Sky Ferreira Everything Is Embarrassing official audio
434-amnesia|DCCJCILiX3o
435-ten-feet-tall|bltr_Dsk5EY
436-i-found|CTspcr3Iaws
437-the-nights|UtF6Jej8yb4
438-boom-clap|AOPMlIIg_38
439-thinking-out-loud|lp-EO5I60KA
440-anything-goes|wQfP1lcJ_eo
441-i-bet-my-life|4ht80uzIhNs
442-imperium|ng4291cptOk
443-lucky-strike|EBk-o5Rg5Ck
444-only-love-can-hurt-like-this|search:Paloma Faith Only Love Can Hurt Like This official audio
445-leave-your-lover|182TRJq9Zt8
446-blank-space|e-ORhEE9VVg
447-clean|AppsjTInqiw
448-ghost-town|Ix8ocFEMa1o
449-hollow-moon-bad-wolf|C_J2S4uKVqw
450-i-really-like-you|qV5lzRHrGeg
451-empty-threat|KNHxwSp-6Og
452-photograph|nSDgHBxUbVQ
453-kill-v-maim|c2EJMd7ZN7w
454-gasoline|zRHNi3QfFlE
455-someone-new|bPJSsAr2iu0
456-til-it-happens-to-you|ZmWBrN7QV6Y
457-genghis-khan|P_SlAzsXa7E
458-stand-by-you|search:Rachel Platten Stand By You official audio
459-good-for-you|1TsVjvEkc4s
460-bird-set-free|KrT_0J6m6y8
461-bad-blood|search:Taylor Swift Bad Blood official audio
462-when-we-were-young|a1IuJLebHgM
463-weak|txCCYBMKdB0
464-into-you|1ekZEVeXwek
465-sit-still-look-pretty|uPHKkewD1G0
466-handclap|Y2V6yjjPbX0
467-say-you-won-t-let-go|0yW7w8F2TVA
468-best-fake-smile|UZme7SwXXws
469-september-song|9ORWF5RkdO0
470-carry-me|vusqQJ56iIM
471-bad-things|QpbQ4I3Eidg
472-this-town|ic1l36GrNOU
473-say-you-do|0ELnlCjfGDw
474-new-romantics|wyK7YuwUWsU
475-out-of-the-woods|JLf9q36UsBk
476-ophelia|pTOC_q0NLTk
477-meant-to-be|zDo0H8Fm7d0
478-feels|ozv4q2ov3Mk
479-attention|nfs8NYg7yQM
480-2u|RqcjBLMaWCg
481-how-would-you-feel-paean|ZZMZiBCRX4c
482-the-cure|vp8VZe5kqEM
483-when-you-die|tmozGmGoJuw
484-one-last-song|7AXo-bYGXI4
485-call-it-what-you-want|V54CEElTF_U
486-gorgeous|EUoe7cf0HYw
487-never-say-die|ifr3O33UpWs
488-monophobia|UG3sfZKtCQI
489-shotgun|v_B3qkp4nO4
490-without-me|ZAfAud_M_mg
491-washing-machine-heart|3vjkh-acmTE
492-ransom|1XzY2ij_vL4
493-goodbyes|ba7mB8oueCY
494-beograd|g020yafYj3U
495-borderline|2g5xkLqIElU
496-physical|9HDEHj2yzew
497-stupid-love|5L6xyaeiV58
498-midnight-sky|search:Miley Cyrus Midnight Sky official audio
499-something-comforting|-C-2AqRD8io
500-diamonds|8RvAKRoIDqU
EOF

echo
echo "Run the benchmarks with:"
echo "  cargo test -p chordai-core --test real_world --test genres -- --ignored --nocapture"
