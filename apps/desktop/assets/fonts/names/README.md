# Display-name fonts

The fonts a person can choose for their display name (`NAME_FONTS` in the web's
`features/profiles/userStyle.ts`), cut down for the desktop app. Each is loaded
into the text system only the first time a name uses it
(`ui/profile/name_style.rs`).

All are licensed under the SIL Open Font License 1.1; each license is the
`<package>-OFL.txt` beside it. Source: the `@fontsource/*` packages the web
client already ships (bold weight only, `*-normal.woff`), merged per font from
the `latin`, `latin-ext`, `cyrillic` and (where the font has it) `arabic`
subsets, hinting dropped, renamed "Zrzur Name <Id>" so they never clash with an
installed copy (the OFL Reserved Font Name rule). CJK and any other script fall
back to Zrzur Sans. Rebuild: `python build.py <web>/node_modules/@fontsource <out>`
(fontTools).

| file | font | package | weight | subsets |
|---|---|---|---|---|
| name-mono.ttf | JetBrains Mono | @fontsource/jetbrains-mono 5.2.5 | 700 | latin, latin-ext, cyrillic |
| name-rounded.ttf | Nunito | @fontsource/nunito 5.3.0 | 800 | latin, latin-ext, cyrillic |
| name-geo.ttf | Outfit | @fontsource/outfit 5.3.0 | 700 | latin, latin-ext |
| name-modern.ttf | Poppins | @fontsource/poppins 5.2.6 | 700 | latin, latin-ext |
| name-elegant.ttf | Raleway | @fontsource/raleway 5.2.6 | 700 | latin, latin-ext, cyrillic |
| name-strong.ttf | Montserrat | @fontsource/montserrat 5.2.7 | 800 | latin, latin-ext, cyrillic |
| name-clear.ttf | Lexend | @fontsource/lexend 5.2.9 | 700 | latin, latin-ext |
| name-soft.ttf | Rubik | @fontsource/rubik 5.3.0 | 700 | latin, latin-ext, cyrillic, arabic |
| name-slab.ttf | Bitter | @fontsource/bitter 5.2.9 | 700 | latin, latin-ext, cyrillic |
| name-classic.ttf | IBM Plex Serif | @fontsource/ibm-plex-serif 5.3.0 | 700 | latin, latin-ext, cyrillic |
| name-comic.ttf | Comic Neue | @fontsource/comic-neue 5.2.6 | 700 | latin |
| name-typewriter.ttf | Space Mono | @fontsource/space-mono 5.2.8 | 700 | latin, latin-ext |
| name-code.ttf | Fira Code | @fontsource/fira-code 5.2.6 | 700 | latin, latin-ext, cyrillic |
| name-kufi.ttf | Noto Sans Arabic | @fontsource/noto-sans-arabic 5.3.0 | 700 | arabic, latin |

Fonts with a character of their own (`build_display.py`) join a Latin and an Arabic face
of the same mood in one file, so that an Arabic name is as special as a Latin one. The web
app ships the same letters as `.woff2`.

| font | Latin letters | Arabic letters |
|---|---|---|
| bubble | Cherry Bomb One (6.0.1) | Baloo Bhaijaan 2 (6.0.3) |
| hero | Bangers (6.0.2) | Lalezar (6.0.2) |
| pixel | Pixelify Sans (6.0.1) | Handjet (6.0.2) |
| castle | Pirata One (6.0.0) | Blaka (6.0.1) |
| rocker | New Rocker (6.0.0) | Rakkas (6.0.1) |
| spooky | Creepster (6.0.0) | Jomhuria (6.0.3) |
| orbit | Orbitron (6.0.0) | Changa (6.0.2) |
| journal | Kalam (6.0.0) | Playpen Sans Arabic (6.0.0) |
| block | Bungee (6.0.3) | Reem Kufi (6.0.2) |
| royal | Cinzel Decorative (6.0.0) | Aref Ruqaa (6.0.0) |
| script | Pacifico (6.0.2) | Lemonada (6.0.2) |
| jolly | Lilita One (6.0.0) | Marhey (6.0.1) |

The web's one system face (serif: Georgia) is not bundled: it is asked for by name and
falls back to Zrzur Sans.
