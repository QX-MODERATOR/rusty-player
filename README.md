<p align="center"><img src="assets/rusty-music.webp" width="100%" alt="Rusty Music, a small, beautiful music player for Windows 11. A copper record turns above a spectrum."></p>
<h1 align="center">Rusty Music</h1>
<p align="center">A small, beautiful music player for Windows 11, written in Rust.<br>Your own files, no account, no tracking.</p>

![A song plays with its spectrum, the lyrics open and light up word by word, and the next song begins](docs/player.webp)

> **State: 0.1, beta.** It has been tried on very few computers so far. Please [say so](https://github.com/QX-MODERATOR/rusty-player/issues) if something does not work.

## What it does

- **Finds your music.** *Find my songs* looks through all disks, usually in a few seconds. Voice messages, sounds of games and recordings are left out, and so are copies.
- **Remembers what you played in Chrome,** if you want. *Songs from Chrome* finds the music among the YouTube and Spotify pages in your history and leaves out other videos and reels. You choose which to add to the queue, and they play in Rusty Music.
- **Shows covers.** From the file, from a picture beside it, or from Deezer. A song without one gets a drawing that is always the same.
- **Sounds good.** Songs blend into each other, on the beat where that fits, and are equally loud, and a sleep timer ends the evening quietly. In the morning your queue can wake you, slowly getting louder. An equalizer with ready sounds and ten sliders remembers what you like for each pair of headphones, and a button at the top sends the music to others. The files are not changed.
- **A home page with mixes:** what you played lately, your artists and what they brought out, a mix for the day and one for each mood, out of your own songs and YouTube's. Follow an artist to hear of new music.
- **Finds any song:** write its name in the bar at the top, press Enter, and it plays from YouTube in the program.
- **Shows lyrics** whose words jump and shine with the singer, from the file itself, [LRCLIB](https://lrclib.net) or YouTube Music, also for Arabic songs. Click a word to play from there. A small line under each can say it in your language. *Rusty Music AI* writes missing ones itself with [Whisper](https://github.com/ggml-org/whisper.cpp), on your PC.
- **Fills the whole screen,** for a party or a TV: the cover, large lyrics and the colours of the cover, which move with the music. A button makes the singer quieter so that you can sing. A right click on the lyrics makes a picture of the lines you like.
- **A page for every artist.** Click a name for the songs that are played most, the albums, your own songs of theirs and a radio.
- **Keeps songs from the web offline,** if you want: one by one from their menu, all that you play, or your favourites, in as much room as you allow. It is off until you switch it on. YouTube's terms do not allow downloading without permission, so this is your decision.
- **Goes on when you close it,** beside the clock, or as a small player above all windows with the line that is sung.
- **A record in three dimensions** in the window, and **on your desktop**, behind your windows, that turns and glows with the music. Put the needle on to play and take it off to pause, turn the record to another part of the song, double-click to keep a moment, scroll to flick through what you played last. *Settings → Show on desktop* turns it off, and *Show over windows* lays it over other programs, clear of their buttons. Its words turn dark or light with what is behind them; for that the program looks at the brightness of that part of the screen, which never leaves your PC.
- **A search bar of glass on your desktop** that looks like a part of the wallpaper. Click it, write, and it grows into a card with your own songs, and songs, artists, albums and playlists from YouTube Music. Drag it and the record wherever you like.
- **Updates itself,** never in the middle of a song. You can turn that off.
- **Favourites and playlists.** A heart on every song, playlists of your own from its menu, and lists that make themselves: *Most played* and *Not heard for a month*. The name above the queue opens them all. Paste the link of a public playlist from Spotify or YouTube into the search to bring it here.
- **Listen together.** You and a friend hear the same song at the same moment, each on your own PC, and both can choose, pause and skip. *Settings → Listen together* makes an invitation to send. Only names and times are sent, encrypted, through public servers (EMQX and HiveMQ) that cannot read them.
- **Your phone is the remote,** if you want. *Settings → Phone remote* shows a code; scan it, and the browser of the phone has the cover or a turning record, the moving lyrics, your playlists, the same search as on the PC, the equalizer and the settings. It can be the speaker too, alone or together with the PC. Nothing has to be installed.
- **Suggests what could come next:** what fits, what you forgot and what you never played, and if your queue is short, songs from YouTube.
- **Goes on like a radio.** Write the name of an artist and choose the radio, or say “Rusty, play like Billie Eilish”: your own songs of that artist and all those on YouTube come together, and nobody else's. Or right-click a song: more and more songs that go well together follow, without end.
- **Listens to you**, if you want: “Rusty, next” or “رستي، التالي”, also over loud music. Say a word three times, and it learns your accent or a word of your own. It keeps learning from what it understood. With a larger model, 292 MB to fetch once, you can say what to play: “Rusty, play Fairuz” or “رستي شغل فيروز”. The recognition runs on your PC and no sound is kept or sent; only the name of a song you do not have goes to YouTube Music, to look for it. Say the name of an artist, and it goes on like a radio.
- **Remembers your place**, to the second.
- **Looks the way you like.** Light and dark, three accents, glass, and a toolbar you can arrange.

It plays MP3, WAV, FLAC, M4A, AAC, OGG, Opus, MP4 and WebM, as far as Windows has the codecs. It works with the media keys and the media controls of Windows.

## Getting it

Download `rusty-music.exe` from the [releases](https://github.com/QX-MODERATOR/rusty-player/releases) and open it, or `rusty-music-ai.exe` (about 590 MB), which also writes missing lyrics. Either is one file. It needs Windows 11, or Windows 10 version 1903 or newer, where the window is solid instead of glass. The file is not signed yet, so Windows may warn about it the first time.

**To remove it,** right-click its icon beside the clock and quit, unpin it from the taskbar, and delete the file you downloaded, *Rusty Music* in the start menu (`%APPDATA%\Microsoft\Windows\Start Menu\Programs`), and the folders `Rusty Player Native` and `Rusty Player` in `%LOCALAPPDATA%`. It changes nothing else in Windows.

## Keys

| Key | |
| --- | --- |
| Space | Play or pause |
| N / P | Next or previous |
| Ctrl+H | The home page |
| I | The mini player |
| Left / Right | Five seconds back or forward |
| Up / Down | Volume |
| M | Mute |
| L | Lyrics |
| H | Favourite |
| S / R | Shuffle, repeat |
| Q | Queue |
| F | The song or its video on the whole screen |
| V | Quiet voice |
| E | Equalizer |
| Ctrl+O | Add files |
| Ctrl+Shift+O | Add a folder |
| Ctrl+K | Find any song and play it |
| [ / ] | Lyrics half a second sooner or later |
| Ctrl+F | Search the queue |
| Ctrl+, | Settings |
| ? | All keys |

A right click on a song opens its menu.

## Privacy

There is no account and no telemetry. This program will not transfer any information to other networked systems unless you ask it to, or a setting below is on. These are asked over the internet, and nobody else:

| | gets | turn it off |
| --- | --- | --- |
| [Deezer](https://www.deezer.com) | the names of songs without a cover, and Arabic names of songs without lyrics | *Settings → Find covers* and *Find lyrics* |
| [YouTube](https://www.youtube.com) | the names of songs Deezer has no cover for, and which songs from the web you play, or are likely to play next; how many like the song that plays | *Settings → Find covers*; do not add songs from the web |
| [LRCLIB](https://lrclib.net), YouTube Music | artist and title of songs you play | *Settings → Find lyrics* |
| YouTube Music, YouTube | what you write in the search bar at the top or on the desktop, also while you write it, or in the search on your phone; for a radio, a page of an artist or a suggestion, the artist or the song | do not use it; *Settings → Suggest songs* |
| YouTube Music | for the home page and its mixes, the artists you hear most, those you follow once a day, and some of your songs | *Settings → Start with the home page*; do not follow anybody, and do not play a mix |
| [Google Translate](https://translate.google.com) | the lyrics of the songs you play, once each | off until you choose a language in *Settings → Translation* |
| [Discord](https://discord.com) | the name, artist and cover of the song that plays, through the Discord on this PC | off until you put a `discord.id` into the folder below and switch it on |
| [Spotify](https://www.spotify.com) | the number of a song or a list you paste, or found in your Chrome history | do not add songs from there |
| [EMQX](https://www.emqx.com), [HiveMQ](https://www.hivemq.com) | while you listen together: your internet address, and encrypted notes that they cannot read | do not use it |
| [AcoustID](https://acoustid.org) | only if you put a key for it into `%LOCALAPPDATA%\Rusty Player Native\acoustid.key` and allow it in your browser: a code made of the sound and the length of songs, never the sound itself | do not put a key there |
| [GitHub](https://github.com) | player updates and, if YouTube playback needs them, downloads and updates for yt-dlp and QuickJS | *Settings → Update automatically*; do not play songs from the web |
| [NuGet](https://www.nuget.org), GitHub | nothing about you; the engine and the larger model for the voice are fetched from there | do not switch on the voice |

**Your Chrome history** is read only after you click *Allow*, and only while you have its window open. A copy of the history file is made in the folder below, only the YouTube and Spotify pages are read from it, and it is deleted right after. Nothing of it is kept or sent, except the songs you add or play, and the numbers of uncertain videos if you click *Let YouTube sort these*. *Stop reading* takes the permission back.

What you played is counted on your computer only, for the suggestions and the lists that make themselves. *Settings → Suggest songs* turns that off and forgets it. How long you listened to each song on each day is written down there as well, for *Your year in music*, a picture you can keep or share; *Settings → Remember listening time* turns that off and deletes it. Everything is kept in `%LOCALAPPDATA%\Rusty Player Native`, and what the player before 0.1.16 had in `%LOCALAPPDATA%\Rusty Player`; delete both folders to remove it all.

**The phone remote** is off until you switch it on. Then the player answers in your own network, and only phones that scanned the code; they get names, covers, lyrics and lists of songs, how loud the singing is, the names of your headphones and speakers, and the music itself while you hear it there, never where the files are. They can change the settings that their page shows, and nothing else. What is sent there is not encrypted, so use it at home and not in a foreign Wi-Fi. *New code* locks out all phones that had the old one.

**If the player fails,** it writes down where, and shows you that report the next time it opens. It is never sent anywhere. You can save or copy it and give it to somebody yourself; your user name is taken out, but names of songs may be in it, so read it first.

## Building it

Get [Rust](https://rustup.rs) and the Visual Studio C++ build tools, then:

```
cargo run --release
```

The program is then `target\release\rusty-music.exe`. `cargo test` and `cargo clippy --all-targets` check it.

All of it is Rust: Windows puts the layers of the window together (`src/native`), the graphics card draws the record (`src/native/disc`), and the sound is decoded by [Symphonia](https://github.com/pdeljanov/Symphonia). The built-in [RustyPipe](https://github.com/TeamPiped/rustypipe) client finds YouTube audio for playback, preloading and offline saves. If it cannot find a working stream, the player tries [yt-dlp](https://github.com/yt-dlp/yt-dlp) and downloads it on first use. If YouTube rate-limits requests, both engines wait. The logo is rendered by the small path tracer in [`assets/logo`](assets/logo).

## Code signing policy

The releases are not signed yet. We want to apply to the [SignPath Foundation](https://signpath.org), which signs free software at no cost.

- **What is released** is built by [GitHub Actions](.github/workflows) from the source in this repository. *Rusty Music AI* also carries [whisper.cpp](https://github.com/ggml-org/whisper.cpp), its model and the libraries of Visual C++, unchanged. Each release is checked and approved by hand.
- **Committer, reviewer and approver:** [QX-MODERATOR](https://github.com/QX-MODERATOR). Changes of others are reviewed before they come in.
- **Privacy:** [what is sent, and to whom](#privacy).

## Licence

Free software under the [GNU GPL, version 3](LICENSE). Parts of `src/color.rs`, `src/desk.rs`, `src/desk.html` and `src/desk.js` come from [Smooth](https://github.com/fursonek/smooth) under the [MIT licence](LICENSE-MIT). *Rusty Music AI* brings whisper.cpp and the Whisper model of OpenAI, both under the MIT licence. The voice model in `assets/call` and its engine, which is fetched when it is switched on, are those of [sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) under the [Apache licence 2.0](https://www.apache.org/licenses/LICENSE-2.0). The model for the names of songs, which is fetched when that is switched on, is [Omnilingual ASR](https://github.com/facebookresearch/omnilingual-asr) of Meta, under the same licence. The Arabic patterns beside it were made with speech from [Supertonic 3](https://huggingface.co/Supertone/supertonic-3). Not affiliated with OpenAI, Meta, Microsoft, Deezer or LRCLIB.
