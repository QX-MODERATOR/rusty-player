//! The player on a phone in the same network. The phone opens a page that this program gives it; everything else is
//! only answered to somebody who has the key, which is in the code on the screen. The key is behind a `#` there, so
//! the phone never sends it as part of an address.
use crate::{
    cover, draw,
    ear::Ear,
    far,
    music::{self, Known},
    online,
    sound::Tap,
    web, Action, Covers,
};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc::{channel, RecvTimeoutError, Sender},
        Arc, Condvar, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tao::event_loop::EventLoopProxy;
use windows::Win32::{
    NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, IP_ADAPTER_ADDRESSES_LH},
    Networking::WinSock::{AF_INET, SOCKADDR_IN},
    Security::Cryptography::{BCryptGenRandom, BCRYPT_USE_SYSTEM_PREFERRED_RNG},
    System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
};

const PAGE: &str = include_str!("phone.html");
const PORT: u16 = 47810;
/// A phone waits so long for something new, and then asks again.
const WAIT: Duration = Duration::from_secs(25);
const GUESTS: usize = 48;
/// Words, then a line that says how the page may behave.
const POLICY: &str =
    "default-src 'none'; img-src 'self' blob: data:; style-src 'unsafe-inline'; script-src 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

/// What a phone wants from the player.
pub enum Order {
    /// One is there that was not there before.
    Hello,
    Do(Value),
    /// One makes the music be heard, or does not any more.
    Sound(bool),
    /// The lists, or the songs of one.
    Lists(Sender<Value>),
    Songs(String, Sender<Value>),
    /// Songs of the PC with these words in their name.
    Find(String, Sender<Value>),
    /// What there is to choose from: headphones, sounds, times, colours.
    Setup(Sender<Value>),
    /// The words of the song that is on.
    Words(Sender<Value>),
    Where(String, Sender<PathBuf>),
}
/// What the player does now, as far as a phone is told.
#[derive(Default)]
pub struct State {
    pub what: Value,
    pub playing: bool,
    pub at: f64,
    pub speed: f64,
}
struct Told {
    state: State,
    since: Instant,
    version: u64,
    /// When a phone asked last.
    asked: Option<Instant>,
}
struct Shared {
    key: String,
    told: Mutex<Told>,
    news: Condvar,
    over: AtomicBool,
    guests: AtomicUsize,
    proxy: Mutex<EventLoopProxy<Action>>,
    covers: Covers,
    tap: Tap,
    /// What was found last, whose pictures may be asked for.
    found: Mutex<Vec<Known>>,
}
pub struct Phone {
    all: Arc<Shared>,
    pub address: SocketAddr,
}
/// Nobody can guess it.
pub fn key() -> Option<String> {
    let mut b = [0u8; 16];
    unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok().then(|| b.iter().map(|b| format!("{b:02x}")).collect())
}
/// Where this PC is for others in the same house: on a cable or a wireless network that leads somewhere.
pub fn here() -> Option<Ipv4Addr> {
    let mut long = 32 * 1024u32;
    let mut room = vec![0u64; long as usize / 8];
    let first = room.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
    if unsafe { GetAdaptersAddresses(AF_INET.0 as u32, GAA_FLAG_INCLUDE_GATEWAYS, None, Some(first), &mut long) } != 0 {
        return None;
    }
    let (mut next, mut all) = (first as *const IP_ADAPTER_ADDRESSES_LH, vec![]);
    while let Some(a) = unsafe { next.as_ref() } {
        next = a.Next;
        // 1 is up; 6 and 71 are Ethernet and Wi-Fi.
        if a.OperStatus.0 != 1 || !matches!(a.IfType, 6 | 71) || a.FirstGatewayAddress.is_null() {
            continue;
        }
        let mut one = a.FirstUnicastAddress;
        while let Some(u) = unsafe { one.as_ref() } {
            one = u.Next;
            if let Some(s) = unsafe { (u.Address.lpSockaddr as *const SOCKADDR_IN).as_ref() } {
                let ip = Ipv4Addr::from(unsafe { s.sin_addr.S_un.S_addr }.to_ne_bytes());
                if ip.is_private() {
                    all.push((a.Ipv4Metric, ip));
                }
            }
        }
    }
    all.into_iter().min().map(|a| a.1)
}
/// Only for somebody in the same network.
fn near(ip: IpAddr) -> bool {
    matches!(ip, IpAddr::V4(ip) if ip.is_private() || ip.is_loopback() || ip.is_link_local())
}

impl Phone {
    pub fn open(key: String, port: u16, proxy: EventLoopProxy<Action>, covers: Covers, tap: Tap) -> io::Result<Phone> {
        // For tests, which must not make Windows ask about its firewall.
        let only: Option<Ipv4Addr> = if cfg!(debug_assertions) { std::env::var("RUSTY_PHONE").ok().and_then(|a| a.parse().ok()) } else { None };
        let on = only.unwrap_or(Ipv4Addr::UNSPECIFIED);
        let ports = [if port == 0 { PORT } else { port }, PORT + 1, 0];
        let (mut door, mut why) = (None, io::Error::from(io::ErrorKind::AddrInUse));
        for p in ports {
            match TcpListener::bind((on, p)) {
                Ok(d) => {
                    door = Some(d);
                    break;
                }
                Err(e) => why = e,
            }
        }
        let door = door.ok_or(why)?;
        let port = door.local_addr()?.port();
        let ip = only.or_else(here).ok_or_else(|| io::Error::other("this PC is in no network"))?;
        let told = Told { state: State::default(), since: Instant::now(), version: 1, asked: None };
        let all = Arc::new(Shared { key, told: Mutex::new(told), news: Condvar::new(), over: false.into(), guests: 0.into(), proxy: Mutex::new(proxy), covers, tap, found: Mutex::default() });
        let shared = all.clone();
        thread::spawn(move || {
            for guest in door.incoming() {
                if shared.over.load(Relaxed) {
                    return;
                }
                let Ok(guest) = guest else { continue };
                if !guest.peer_addr().is_ok_and(|a| near(a.ip())) || shared.guests.load(Relaxed) >= GUESTS {
                    continue;
                }
                shared.guests.fetch_add(1, Relaxed);
                let shared = shared.clone();
                thread::spawn(move || {
                    let _ = shared.serve(guest);
                    shared.guests.fetch_sub(1, Relaxed);
                });
            }
        });
        Ok(Phone { all, address: SocketAddr::from((ip, port)) })
    }
    /// What the code on the screen says.
    pub fn link(&self) -> String {
        format!("http://{}/#{}", self.address, self.all.key)
    }
    pub fn tell(&self, state: State) {
        let mut told = self.all.told.lock().unwrap();
        (told.state, told.since) = (state, Instant::now());
        told.version += 1;
        self.all.news.notify_all();
    }
    /// Where a phone believes the song to be.
    pub fn believes(&self) -> f64 {
        self.all.told.lock().unwrap().at()
    }
}
impl Drop for Phone {
    fn drop(&mut self) {
        self.all.over.store(true, Relaxed);
        self.all.news.notify_all();
        // The door only looks up when somebody knocks.
        let _ = TcpStream::connect_timeout(&SocketAddr::from((Ipv4Addr::LOCALHOST, self.address.port())), Duration::from_millis(200));
    }
}
impl Told {
    fn at(&self) -> f64 {
        self.state.at + if self.state.playing { self.since.elapsed().as_secs_f64() * self.state.speed } else { 0.0 }
    }
}

struct Asked {
    what: String,
    path: String,
    query: Vec<(String, String)>,
    key: String,
    body: Vec<u8>,
}
impl Asked {
    fn get(&self, name: &str) -> &str {
        self.query.iter().find(|q| q.0 == name).map_or("", |q| &q.1)
    }
}
/// `%D8%A7` and `+` as they were written.
fn plain(s: &str) -> String {
    let (b, mut out, mut i) = (s.as_bytes(), vec![], 0);
    while i < b.len() {
        let two = (b[i] == b'%').then(|| b.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(two.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
        i += if two.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn read(from: impl Read) -> io::Result<Asked> {
    let bad = || io::Error::from(io::ErrorKind::InvalidData);
    // Nobody has so much to say.
    let mut from = BufReader::new(from.take(16 * 1024));
    let mut line = String::new();
    from.read_line(&mut line)?;
    let mut words = line.split_whitespace();
    let (Some(what), Some(target)) = (words.next(), words.next()) else { return Err(bad()) };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query.split('&').filter_map(|p| p.split_once('=')).map(|(k, v)| (plain(k), plain(v))).collect();
    let mut asked = Asked { what: what.into(), path: path.into(), query, key: String::new(), body: vec![] };
    let mut long = 0usize;
    loop {
        let mut line = String::new();
        if from.read_line(&mut line)? == 0 {
            return Err(bad());
        }
        let Some((name, value)) = line.trim_end().split_once(':') else { break };
        match &name.to_ascii_lowercase()[..] {
            "x-key" => asked.key = value.trim().into(),
            "content-length" => long = value.trim().parse().map_err(|_| bad())?,
            _ => (),
        }
    }
    if long > 4096 {
        return Err(bad());
    }
    asked.body = vec![0; long];
    from.read_exact(&mut asked.body)?;
    Ok(asked)
}
/// Takes as long for a wrong key as for the right one.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |d, (a, b)| d | (a ^ b)) == 0
}
struct Answer(&'static str, &'static str, Vec<u8>);
impl From<Value> for Answer {
    fn from(v: Value) -> Answer {
        Answer("200 OK", "application/json; charset=utf-8", v.to_string().into_bytes())
    }
}
fn no(why: &'static str) -> Answer {
    Answer(why, "text/plain", vec![])
}

impl Shared {
    fn serve(&self, mut guest: TcpStream) -> io::Result<()> {
        guest.set_read_timeout(Some(Duration::from_secs(5)))?;
        guest.set_write_timeout(Some(Duration::from_secs(10)))?;
        let Answer(how, kind, body) = match read(&guest) {
            Ok(asked) if asked.path == "/voice" && asked.what == "GET" && self.knows(&asked) => return self.voice(guest),
            Ok(asked) if asked.path == "/sound" && asked.what == "GET" && self.knows(&asked) => return self.sound(guest),
            Ok(asked) => self.answer(&asked),
            Err(_) => no("400 Bad Request"),
        };
        write!(
            guest,
            "HTTP/1.1 {how}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: {POLICY}\r\nConnection: close\r\n\r\n",
            body.len()
        )?;
        guest.write_all(&body)?;
        guest.flush()
    }
    fn knows(&self, a: &Asked) -> bool {
        !self.over.load(Relaxed) && same(&a.key, &self.key)
    }
    /// How loud the singing is, again and again until the phone goes: only numbers, nothing that could be listened to.
    fn voice(&self, mut guest: TcpStream) -> io::Result<()> {
        guest.set_nodelay(true)?;
        write!(guest, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n")?;
        // Some browsers keep the first bytes until there are more of them.
        guest.write_all(&[b' '; 1024])?;
        let (mut ear, mut last, mut told) = (Ear::default(), Instant::now(), Instant::now());
        while !self.over.load(Relaxed) {
            let (playing, at, seen) = self.tap.now();
            let gone = std::mem::replace(&mut last, Instant::now()).elapsed().as_secs_f32().min(0.3);
            // While it is paused only now and then, to notice when the phone has gone.
            if playing || told.elapsed() > Duration::from_secs(2) {
                let [voice, deep, high] = if playing { ear.hear(&seen, gone) } else { [0.0; 3] };
                guest.write_all(format!("{at:.3} {voice:.2} {deep:.2} {high:.2} {}\n", playing as u8).as_bytes())?;
                told = Instant::now();
            }
            thread::sleep(Duration::from_millis(33));
        }
        Ok(())
    }
    /// The music itself, each part with the time at which it is to be heard.
    fn sound(&self, mut guest: TcpStream) -> io::Result<()> {
        guest.set_nodelay(true)?;
        guest.set_write_timeout(Some(Duration::from_secs(3)))?;
        write!(guest, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n")?;
        let there = self.tap.join();
        self.send(Order::Sound(true));
        let nothing = far::pack(std::iter::empty(), 0.0);
        let gone = loop {
            if self.over.load(Relaxed) {
                break Ok(());
            }
            let sent = match there.from.recv_timeout(Duration::from_secs(1)) {
                Ok(b) => guest.write_all(&b),
                // To notice when the phone has gone.
                Err(RecvTimeoutError::Timeout) => guest.write_all(&nothing),
                Err(RecvTimeoutError::Disconnected) => break Ok(()),
            };
            if sent.is_err() {
                break sent;
            }
        };
        drop(there);
        drop(guest);
        // It may have stumbled only, and come again.
        if gone.is_err() {
            thread::sleep(Duration::from_millis(2500));
        }
        self.send(Order::Sound(false));
        gone
    }
    fn answer(&self, a: &Asked) -> Answer {
        match (&a.what[..], &a.path[..]) {
            ("GET", "/") => return Answer("200 OK", "text/html; charset=utf-8", PAGE.into()),
            ("GET", "/icon.png") => return Answer("200 OK", "image/png", include_bytes!("../assets/toolbar.png").to_vec()),
            _ => (),
        }
        if !self.knows(a) {
            return no("401 Unauthorized");
        }
        let gone = || no("404 Not Found");
        match (&a.what[..], &a.path[..]) {
            ("GET", "/state") => self.state(a.get("since").parse().unwrap_or(0)),
            ("GET", "/clock") => json!(far::clock(Instant::now())).into(),
            ("GET", "/lists") => self.ask(Order::Lists).map_or_else(gone, Answer::from),
            ("GET", "/songs") => self.ask(|to| Order::Songs(a.get("list").into(), to)).map_or_else(gone, Answer::from),
            ("GET", "/own") => self.ask(|to| Order::Find(a.get("q").into(), to)).map_or_else(gone, Answer::from),
            ("GET", "/setup") => self.ask(Order::Setup).map_or_else(gone, Answer::from),
            ("GET", "/art") => self.art(a.get("video")).unwrap_or_else(gone),
            ("GET", "/words") => self.ask(Order::Words).map_or_else(gone, Answer::from),
            ("GET", "/cover") => self.cover(a.get("song"), a.get("side").parse().unwrap_or(96)).unwrap_or_else(gone),
            ("GET", "/find") if !a.get("q").trim().is_empty() => match music::search(a.get("q").trim()).map(|f| f.songs) {
                Ok(all) => {
                    let told = json!(all
                        .iter()
                        .map(|k| json!({"video": k.id, "title": k.title, "artist": k.artist, "long": k.long, "sings": music::sings(&k.artist, a.get("q").trim())}))
                        .collect::<Vec<_>>());
                    let mut found = self.found.lock().unwrap();
                    found.extend(all);
                    let old = found.len().saturating_sub(120);
                    found.drain(..old);
                    told.into()
                }
                Err(_) => no("502 Bad Gateway"),
            },
            ("POST", "/do") => match serde_json::from_slice::<Value>(&a.body) {
                Ok(what) if what.is_object() => {
                    self.send(Order::Do(what));
                    json!({}).into()
                }
                _ => no("400 Bad Request"),
            },
            _ => gone(),
        }
    }
    fn send(&self, o: Order) {
        let _ = self.proxy.lock().unwrap().send_event(Action::Phone(o));
    }
    fn ask<T>(&self, order: impl FnOnce(Sender<T>) -> Order) -> Option<T> {
        let (to, answer) = channel();
        self.send(order(to));
        answer.recv_timeout(Duration::from_secs(4)).ok()
    }
    /// Once it is not what the phone knows any more.
    fn state(&self, known: u64) -> Answer {
        let mut told = self.told.lock().unwrap();
        if told.asked.replace(Instant::now()).is_none_or(|t| t.elapsed() > Duration::from_secs(120)) {
            self.send(Order::Hello);
        }
        if known == told.version {
            told = self.news.wait_timeout_while(told, WAIT, |t| t.version == known && !self.over.load(Relaxed)).unwrap().0;
        }
        if self.over.load(Relaxed) {
            return no("401 Unauthorized");
        }
        told.asked = Some(Instant::now());
        let mut v = told.state.what.clone();
        (v["version"], v["at"]) = (told.version.into(), told.at().into());
        v.into()
    }
    /// The picture of a song that was found. The PC fetches it, so that nobody else hears of the phone.
    fn art(&self, id: &str) -> Option<Answer> {
        let known = self.found.lock().unwrap().iter().rev().find(|k| k.id == id).cloned()?;
        let bytes = music::art(&known)?;
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let small = draw::decode(&bytes, 96).and_then(|p| draw::jpeg(&p, (96, 96))).ok()?;
        Some(Answer("200 OK", "image/jpeg", small))
    }
    fn cover(&self, song: &str, side: u32) -> Option<Answer> {
        let path = self.ask(|to| Order::Where(song.into(), to))?;
        let art = cover::own(&path).or_else(|| online::kept(&self.covers.0, &path)).unwrap_or_else(|| cover::drawn_for(&path));
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let side = side.clamp(48, 800);
        let small = draw::decode(&art.bytes, side).and_then(|p| draw::jpeg(&p, (side, side))).map_err(|e| eprintln!("No cover for the phone {e}")).ok()?;
        Some(Answer("200 OK", "image/jpeg", small))
    }
}
/// A song that a phone has found, if that can be one.
pub fn found(v: &Value) -> Option<PathBuf> {
    let text = |k: &str| v[k].as_str().unwrap_or_default().trim().to_owned();
    let (id, title, artist) = (text("video"), text("title"), text("artist"));
    let name: String = if artist.is_empty() { title } else { format!("{artist} - {title}") }.chars().take(150).collect();
    let path = web::path("youtube", &id, &name);
    web::of(&path).is_some().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_is_asked_is_read() {
        let a = read(&b"POST /do?q=%D8%A7+b%2 HTTP/1.1\r\nHost: x\r\nX-Key:  k \r\nContent-Length: 2\r\n\r\n{}"[..]).unwrap();
        assert_eq!((&a.what[..], &a.path[..], a.get("q"), &a.key[..], &a.body[..]), ("POST", "/do", "ا b%2", "k", &b"{}"[..]));
        assert!(read(&b"GET / HTTP/1.1\r\nHost: x"[..]).is_err());
        assert!(read(&b"POST /do HTTP/1.1\r\nContent-Length: 99999\r\n\r\n"[..]).is_err());
        let endless = std::iter::repeat_n(b"X: y\r\n", 9000).flatten().copied().collect::<Vec<u8>>();
        assert!(read(&[&b"GET / HTTP/1.1\r\n"[..], &endless].concat()[..]).is_err());
    }
    #[test]
    fn only_the_key_opens() {
        let k = key().unwrap();
        assert!(k.len() == 32 && k != key().unwrap() && same(&k, &k) && !same(&k, "") && !same(&k, &k[1..]) && !same(&k, &key().unwrap()));
        assert!(near("192.168.1.5".parse().unwrap()) && near("10.0.0.2".parse().unwrap()) && !near("8.8.8.8".parse().unwrap()) && !near("172.32.0.1".parse().unwrap()));
    }
    #[test]
    #[ignore = "needs a network"]
    fn this_pc_has_an_address() {
        assert!(here().is_some_and(|ip| ip.is_private()));
    }
    #[test]
    fn only_a_video_can_be_found() {
        let of = |id: &str| found(&json!({"video": id, "title": "T/x", "artist": "A"}));
        assert_eq!(of("dQw4w9WgXcQ").and_then(|p| web::of(&p).map(|w| w.1.to_owned())), Some("dQw4w9WgXcQ".into()));
        assert!(of("../../../x").is_none() && of("").is_none() && of("--exec=calc").is_none());
    }
}
