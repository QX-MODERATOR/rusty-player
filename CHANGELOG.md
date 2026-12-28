# Rusty Music 0.1.2 (beta)

The first public version of a small music player for Windows 11.

### Highlights

- **Finds your music:** looks through your disks for songs and skips voice messages, games and recordings
- **Album covers:** from the file, its folder or Deezer
- **Recognises songs by their sound:** *Listen and identify* asks AcoustID what a recording is
- **Lyrics:** they open by themselves and light up word by word, if LRCLIB has them
- **Suggestions:** three songs of your queue that could come next
- **Easy listening:** blended songs, even loudness and a sleep timer
- **Remembers your place:** opens on the same song, at the same second
- **Your look:** light and dark, accent colours and a toolbar you can arrange

### Privacy

No account and no tracking. Finding covers sends song names to Deezer and, for songs it does not know, a code made of their sound to AcoustID. The sound itself never leaves your computer. Finding lyrics sends artist and title to LRCLIB. Both can be turned off in the settings.

### Install

Download `rusty-music.exe` and open it. It needs Windows 11 and Microsoft Edge WebView2.
The file is not signed yet, so Windows may show a warning.

### Known limits

- Most lyrics only say when a line begins, so the time of each word is an estimate
- Tested on very few computers so far
- No automatic updates yet
- Some formats depend on the codecs installed in Windows
