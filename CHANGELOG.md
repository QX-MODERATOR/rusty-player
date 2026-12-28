# Rusty Music 0.1.11 (beta)

New: **a first look at the next player, written in Rust alone.** Everything you know stays as it is; the new one is there to try.

- Draws its own window and plays its own sound, without WebView2
- Songs, lists, menus and buttons move smoothly; *Reduce motion* switches that off
- Plays files, videos, YouTube and Spotify links, and puts the record on your desktop
- Starts with your queue and your settings, once this version has been open, and keeps its own from then on
- Does not write lyrics with AI yet

**To try it**, copy `rusty-music.exe`, name the copy `Rusty Music Native.exe` and open it.

### Which file?

- **rusty-music.exe**, *Rusty Music*: small, about 8 MB
- **rusty-music-ai.exe**, *Rusty Music AI*: about 590 MB, and as much again once it is unpacked. Whisper is inside and writes lyrics for songs on your PC that nobody has written down. It works without internet, may mishear words, and is slower on older PCs. Later updates are small

### Highlights

- **A record on your desktop:** cover, needle, sung line and a glow that follows the music
- **Finds your music:** looks through your disks for songs and skips voice messages, games and recordings
- **Album covers:** from the file, its folder, Deezer or YouTube
- **Recognises songs by their sound:** *Listen and identify* asks AcoustID what a recording is
- **Lyrics:** they open by themselves and light up word by word, if LRCLIB has them
- **Suggestions:** three songs of your queue that could come next
- **Easy listening:** blended songs, even loudness and a sleep timer
- **Remembers your place:** opens on the same song, at the same second
- **Your look:** light and dark, accent colours and a toolbar you can arrange

### Privacy

No account and no tracking. Finding covers sends song names to Deezer and YouTube and, for songs they do not know, a code made of their sound to AcoustID. The sound itself never leaves your computer. Finding lyrics sends artist and title to LRCLIB, and Arabic ones to Deezer as well. Lyrics by AI are written on your computer and sent nowhere. Both can be turned off in the settings, and so can asking GitHub for new versions.

Your Chrome history is read only if you allow it, and only on your computer. Songs from the web are played by YouTube, which sees which ones you play. The new player gets their sound with yt-dlp, which it downloads from GitHub the first time.

### Install

Download one of the two files and open it. It needs Windows 11 and Microsoft Edge WebView2.
The file is not signed yet, so Windows may show a warning.

### Known limits

- Most lyrics only say when a line begins, so the time of each word is an estimate
- Tested on very few computers so far
- Some formats depend on the codecs installed in Windows
