//! Tells the Discord on this PC what plays, so that friends see it beside the name. Discord wants a number for every
//! program that does this, which somebody gets for free at discord.com/developers. It lies in `discord.id`.
use crate::{sound::Tried, web};
use serde_json::{json, Value};
use std::{
    fs,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::mpsc::{channel, RecvTimeoutError, Sender},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
    pub path: PathBuf,
    pub title: String,
    pub artist: String,
    /// In seconds.
    pub at: f64,
    pub length: f64,
}
pub struct Discord(Sender<Option<Song>>);

pub fn number(dir: &Path) -> Option<String> {
    let all = fs::read_to_string(dir.join("discord.id")).ok()?;
    Some(all.trim().to_owned()).filter(|n| (15..=22).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}
fn say(pipe: &mut File, kind: u32, what: &Value) -> Tried<()> {
    let text = what.to_string();
    let mut all = [kind.to_le_bytes(), (text.len() as u32).to_le_bytes()].concat();
    all.extend(text.bytes());
    pipe.write_all(&all)?;
    Ok(())
}
fn hear(pipe: &mut File) -> Tried<Value> {
    let mut head = [0; 8];
    pipe.read_exact(&mut head)?;
    let (kind, size) = (u32::from_le_bytes([0, 1, 2, 3].map(|i| head[i])), u32::from_le_bytes([4, 5, 6, 7].map(|i| head[i])));
    if size > 1 << 20 {
        return Err("this is not Discord".into());
    }
    let mut text = vec![0; size as usize];
    pipe.read_exact(&mut text)?;
    if kind == 2 {
        return Err(format!("Discord says {}", String::from_utf8_lossy(&text)).into());
    }
    Ok(serde_json::from_slice(&text)?)
}
fn reach(number: &str) -> Tried<File> {
    let mut pipe = (0..10).find_map(|i| fs::OpenOptions::new().read(true).write(true).open(format!(r"\\.\pipe\discord-ipc-{i}")).ok()).ok_or("Discord is not open")?;
    say(&mut pipe, 0, &json!({"v": 1, "client_id": number}))?;
    hear(&mut pipe)?;
    Ok(pipe)
}
/// Texts there have two letters at least, and not too many.
fn text(s: &str) -> String {
    let s: String = s.chars().take(120).collect();
    if s.chars().count() < 2 {
        format!("{s}  ")
    } else {
        s
    }
}
fn activity(s: &Song, now: f64) -> Value {
    let begun = now - s.at;
    let mut a = json!({
        "type": 2,
        "details": text(&s.title),
        "timestamps": {"start": (begun * 1000.0) as u64, "end": ((begun + s.length) * 1000.0) as u64},
    });
    if !s.artist.is_empty() {
        a["state"] = text(&s.artist).into();
    }
    if let Some((web::YOUTUBE, id)) = web::of(&s.path) {
        a["assets"] = json!({"large_image": format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"), "large_text": text(&s.title)});
        a["buttons"] = json!([{"label": "Listen", "url": format!("https://music.youtube.com/watch?v={id}")}]);
    }
    a
}
impl Discord {
    pub fn new(number: String) -> Discord {
        let (tell, told) = channel::<Option<Song>>();
        std::thread::spawn(move || {
            let (mut pipe, mut count) = (None, 0u64);
            // What it does not know yet, because it was not open.
            let mut left: Option<Option<(Song, f64)>> = None;
            let clock = || SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
            loop {
                match told.recv_timeout(Duration::from_secs(20)) {
                    Ok(new) => left = Some(new.map(|s| (s, clock()))),
                    Err(RecvTimeoutError::Timeout) => (),
                    Err(RecvTimeoutError::Disconnected) => return,
                }
                // Who goes on quickly through the songs is only told about the last.
                while let Ok(new) = told.recv_timeout(Duration::from_millis(600)) {
                    left = Some(new.map(|s| (s, clock())));
                }
                let Some(what) = &left else { continue };
                if pipe.is_none() {
                    pipe = reach(&number).ok();
                }
                let Some(p) = &mut pipe else { continue };
                count += 1;
                let show = what.as_ref().map(|(s, since)| activity(s, *since));
                let all = json!({"cmd": "SET_ACTIVITY", "nonce": count.to_string(), "args": {"pid": std::process::id(), "activity": show}});
                match say(p, 1, &all).and_then(|()| hear(p)) {
                    Ok(_) => left = None,
                    Err(e) => {
                        eprintln!("Discord was not told {e}");
                        pipe = None;
                    }
                }
            }
        });
        Discord(tell)
    }
    pub fn tell(&self, song: Option<Song>) {
        let _ = self.0.send(song);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn friends_see_the_song() {
        let s = Song { path: web::path(web::YOUTUBE, "JGwWNGJdvx8", "Ed Sheeran - Shape of You"), title: "Shape of You".into(), artist: "Ed Sheeran".into(), at: 10.0, length: 200.0 };
        let a = activity(&s, 1000.0);
        assert_eq!((a["type"].as_u64(), a["timestamps"]["start"].as_u64(), a["timestamps"]["end"].as_u64()), (Some(2), Some(990_000), Some(1_190_000)));
        assert!(a["assets"]["large_image"].as_str().unwrap().contains("JGwWNGJdvx8") && a["state"] == "Ed Sheeran");
        let a = activity(&Song { path: "C:/a.mp3".into(), title: "x".into(), artist: String::new(), ..s }, 1000.0);
        assert!(a["assets"].is_null() && a["state"].is_null() && a["details"] == "x  ");
    }
}
