//! A room in which players on different PCs meet, to play the same at the same time. Nobody has a server for that, so
//! they send each other short notes through two public ones that pass on what they get (MQTT). What is in a note only
//! somebody can read who has the code of the room: the key and the place are made from it, and neither is ever sent.
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use windows::{
    core::{h, Result as Win, HSTRING},
    Foundation::{TypedEventHandler, Uri},
    Networking::Sockets::{MessageWebSocket, MessageWebSocketMessageReceivedEventArgs, SocketMessageType},
    Storage::Streams::DataWriter,
    Win32::{
        Security::Cryptography::{
            BCryptDecrypt, BCryptDeriveKeyPBKDF2, BCryptDestroyKey, BCryptEncrypt, BCryptGenRandom, BCryptGenerateSymmetricKey, BCRYPT_AES_GCM_ALG_HANDLE, BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO,
            BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION, BCRYPT_FLAGS, BCRYPT_HMAC_SHA256_ALG_HANDLE, BCRYPT_KEY_HANDLE, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
        },
        System::Com::{CoInitializeEx, COINIT_MULTITHREADED},
    },
};

/// Both are used at once, so one of them may fail.
const PLACES: [&str; 2] = ["wss://broker.emqx.io:8084/mqtt", "wss://broker.hivemq.com:8884/mqtt"];
/// Without those that look like another one.
const LETTERS: &[u8; 32] = b"abcdefghjkmnpqrstuvwxyz023456789";
const MARK: &str = "rusty-";
/// Whoever wants to guess a code has to do this for each.
const TURNS: u64 = 300_000;
/// How often it says that it is still there, and when it does not believe that of a server.
const PING: Duration = Duration::from_secs(20);
const DEAF: Duration = Duration::from_secs(50);
const LONGEST: usize = 4096;
const TAG: usize = 16;
const NONCE: usize = 12;

fn dice<const N: usize>() -> [u8; N] {
    let mut b = [0; N];
    assert!(unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok());
    b
}
/// A new code: `rusty-abcd-efgh-jkmn`.
pub fn code() -> String {
    let all: Vec<char> = dice::<12>().iter().map(|b| LETTERS[*b as usize % 32] as char).collect();
    MARK.to_owned() + &all.chunks(4).map(String::from_iter).collect::<Vec<_>>().join("-")
}
/// The code in an invitation, however it was written.
pub fn read(text: &str) -> Option<String> {
    let text = text.to_lowercase();
    text.match_indices(MARK).find_map(|(i, _)| {
        let rest = text[i + MARK.len()..].split(|c: char| !c.is_ascii_alphanumeric() && c != '-').next()?;
        let all: Vec<char> = rest.chars().filter(|c| *c != '-').collect();
        let good = all.len() == 12 && all.iter().all(|c| LETTERS.contains(&(*c as u8)));
        good.then(|| MARK.to_owned() + &all.chunks(4).map(String::from_iter).collect::<Vec<_>>().join("-"))
    })
}

struct Key(BCRYPT_KEY_HANDLE);
unsafe impl Send for Key {}
unsafe impl Sync for Key {}
impl Drop for Key {
    fn drop(&mut self) {
        let _ = unsafe { BCryptDestroyKey(self.0) };
    }
}
/// The key of a room, and the name under which its notes are passed on.
fn made_of(code: &str) -> Option<(Key, String)> {
    let mut b = [0; 48];
    unsafe { BCryptDeriveKeyPBKDF2(BCRYPT_HMAC_SHA256_ALG_HANDLE, Some(code.as_bytes()), Some(b"Rusty Music, a room"), TURNS, &mut b, 0) }.ok().ok()?;
    let mut key = BCRYPT_KEY_HANDLE::default();
    unsafe { BCryptGenerateSymmetricKey(BCRYPT_AES_GCM_ALG_HANDLE, &mut key, None, &b[..32], 0) }.ok().ok()?;
    Some((Key(key), format!("rusty-music/{}", b[32..].iter().map(|b| format!("{b:02x}")).collect::<String>())))
}
fn about(nonce: &mut [u8], tag: &mut [u8]) -> BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
    BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO {
        cbSize: size_of::<BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO>() as u32,
        dwInfoVersion: BCRYPT_AUTHENTICATED_CIPHER_MODE_INFO_VERSION,
        pbNonce: nonce.as_mut_ptr(),
        cbNonce: nonce.len() as u32,
        pbTag: tag.as_mut_ptr(),
        cbTag: tag.len() as u32,
        ..Default::default()
    }
}
impl Key {
    /// Something random, the proof that it was not changed, and what nobody else can read.
    fn seal(&self, plain: &[u8]) -> Option<Vec<u8>> {
        let (mut nonce, mut tag, mut out, mut n) = (dice::<NONCE>(), [0; TAG], vec![0; plain.len()], 0);
        let how = about(&mut nonce, &mut tag);
        unsafe { BCryptEncrypt(self.0, Some(plain), Some(&how as *const _ as _), None, Some(&mut out), &mut n, BCRYPT_FLAGS(0)) }.ok().ok()?;
        Some([&nonce[..], &tag, &out].concat())
    }
    fn open(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        let (mut nonce, rest) = sealed.split_first_chunk::<NONCE>().map(|(a, b)| (*a, b))?;
        let (mut tag, rest) = rest.split_first_chunk::<TAG>().map(|(a, b)| (*a, b))?;
        let (mut out, mut n) = (vec![0; rest.len()], 0);
        let how = about(&mut nonce, &mut tag);
        unsafe { BCryptDecrypt(self.0, Some(rest), Some(&how as *const _ as _), None, Some(&mut out), &mut n, BCRYPT_FLAGS(0)) }.ok().ok()?;
        Some(out)
    }
}

// The few words of MQTT that are needed.
fn words(s: &[u8]) -> Vec<u8> {
    [&(s.len() as u16).to_be_bytes()[..], s].concat()
}
fn packet(kind: u8, body: &[u8]) -> Vec<u8> {
    let (mut all, mut n) = (vec![kind], body.len());
    loop {
        all.push((n % 128) as u8 | if n > 127 { 128 } else { 0 });
        n /= 128;
        if n == 0 {
            break;
        }
    }
    all.extend(body);
    all
}
type Packet<'a> = (u8, &'a [u8], usize);
/// The first packet, and how long it is with its head. `Err` if this can be none.
fn first(b: &[u8]) -> Result<Option<Packet<'_>>, ()> {
    let (mut long, mut at) = (0usize, 1);
    loop {
        let Some(x) = b.get(at) else { return Ok(None) };
        long |= (*x as usize & 127) << (7 * (at - 1));
        at += 1;
        if x & 128 == 0 {
            break;
        }
        if at > 4 {
            return Err(());
        }
    }
    if long > LONGEST * 2 {
        return Err(());
    }
    Ok(b.get(at..at + long).map(|body| (b[0], body, at + long)))
}
/// What is in a note that was passed on.
fn note(body: &[u8]) -> Option<&[u8]> {
    let n = u16::from_be_bytes(*body.first_chunk()?) as usize;
    body.get(2 + n..)
}

/// What happens in a room.
#[derive(Debug)]
pub enum News {
    /// Whether it can be reached at all.
    Open(bool),
    /// Somebody, by a number they gave themselves, says something. When it came is important.
    Said(String, Value, Instant),
}
enum Post {
    Note(Arc<Vec<u8>>),
    Came(Vec<u8>),
    Gone,
}
struct Shared {
    key: Key,
    place: String,
    me: String,
    /// The last note of everybody. The other server brings it as well.
    last: Mutex<HashMap<String, u64>>,
    open: Mutex<[bool; PLACES.len()]>,
    tell: Box<dyn Fn(News) + Send + Sync>,
}
pub struct Room {
    all: Arc<Shared>,
    out: Vec<Sender<Post>>,
    count: u64,
}
impl Room {
    /// Goes into the room with this code. That takes a moment.
    pub fn enter(code: &str, tell: impl Fn(News) + Send + Sync + 'static) -> Option<Room> {
        let (key, place) = made_of(code)?;
        let me = dice::<8>().iter().map(|b| format!("{b:02x}")).collect();
        let all = Arc::new(Shared { key, place, me, last: Mutex::default(), open: Mutex::default(), tell: Box::new(tell) });
        let one = |i: usize| {
            let (to, from) = channel();
            let (all, back) = (all.clone(), to.clone());
            thread::spawn(move || {
                let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                all.stay(i, back, from);
            });
            to
        };
        let out = (0..PLACES.len()).map(one).collect();
        Some(Room { all, out, count: 0 })
    }
    pub fn me(&self) -> &str {
        &self.all.me
    }
    pub fn say(&mut self, mut what: Value) {
        self.count += 1;
        (what["i"], what["n"]) = (json!(self.all.me), json!(self.count));
        let Some(b) = self.all.key.seal(what.to_string().as_bytes()).filter(|b| b.len() <= LONGEST) else { return };
        let b = Arc::new(packet(0x30, &[words(self.all.place.as_bytes()), b].concat()));
        for o in &self.out {
            let _ = o.send(Post::Note(b.clone()));
        }
    }
}
impl Drop for Room {
    fn drop(&mut self) {
        self.say(json!({"k": "bye"}));
        for o in &self.out {
            let _ = o.send(Post::Gone);
        }
    }
}
impl Shared {
    fn opens(&self, i: usize, is: bool) {
        let mut all = self.open.lock().unwrap();
        let was = all.contains(&true);
        all[i] = is;
        let now = all.contains(&true);
        if was != now {
            (self.tell)(News::Open(now));
        }
    }
    /// With one of the servers, again and again until the room is left.
    fn stay(&self, i: usize, back: Sender<Post>, from: Receiver<Post>) {
        let mut rest = Duration::from_secs(2);
        loop {
            let begun = Instant::now();
            let left = self.talk(i, &back, &from).unwrap_or_else(|e| {
                eprintln!("A room cannot be reached {e}");
                false
            });
            if left {
                return;
            }
            self.opens(i, false);
            if begun.elapsed() > Duration::from_secs(60) {
                rest = Duration::from_secs(2);
            }
            // What is said meanwhile is said anew later.
            let until = Instant::now() + rest;
            while let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
                match from.recv_timeout(left) {
                    Ok(Post::Gone) | Err(RecvTimeoutError::Disconnected) => return,
                    _ => (),
                }
            }
            rest = (rest * 2).min(Duration::from_secs(30));
        }
    }
    /// Says whether the room was left.
    fn talk(&self, i: usize, back: &Sender<Post>, from: &Receiver<Post>) -> Win<bool> {
        let s = MessageWebSocket::new()?;
        s.Control()?.SetMessageType(SocketMessageType::Binary)?;
        s.Control()?.SupportedProtocols()?.Append(h!("mqtt"))?;
        let came = back.clone();
        s.MessageReceived(&TypedEventHandler::<MessageWebSocket, MessageWebSocketMessageReceivedEventArgs>::new(move |_, e| {
            let read = || -> Win<Vec<u8>> {
                let r = e.ok()?.GetDataReader()?;
                let mut b = vec![0; r.UnconsumedBufferLength()? as usize];
                r.ReadBytes(&mut b)?;
                Ok(b)
            };
            // Nothing is what it says when the connection has ended.
            let _ = came.send(Post::Came(read().unwrap_or_default()));
            Ok(())
        }))?;
        s.ConnectAsync(&Uri::CreateUri(&HSTRING::from(PLACES[i]))?)?.join()?;
        let writer = DataWriter::CreateDataWriter(&s.OutputStream()?)?;
        let send = |b: &[u8]| -> Win<()> {
            writer.WriteBytes(b)?;
            writer.StoreAsync()?.join().map(|_| ())
        };
        let name = dice::<10>().iter().map(|b| format!("{b:02x}")).collect::<String>();
        // Version 4, with nothing kept of us, and a minute of silence at the most.
        send(&packet(0x10, &[words(b"MQTT"), vec![4, 2, 0, 60], words(name.as_bytes())].concat()))?;
        send(&packet(0x82, &[vec![0, 1], words(self.place.as_bytes()), vec![0]].concat()))?;
        let (mut heard, mut pinged, mut rest) = (Instant::now(), Instant::now(), vec![]);
        loop {
            match from.recv_timeout(Duration::from_secs(5)) {
                Ok(Post::Note(b)) => send(&b)?,
                Ok(Post::Came(b)) if b.is_empty() => return Ok(false),
                Ok(Post::Came(b)) => {
                    heard = Instant::now();
                    rest.extend(b);
                    loop {
                        let Ok(one) = first(&rest) else { return Ok(false) };
                        let Some((kind, body, long)) = one else { break };
                        match kind >> 4 {
                            3 => self.hear(note(body)),
                            9 => self.opens(i, true),
                            _ => (),
                        }
                        rest.drain(..long);
                    }
                }
                Ok(Post::Gone) | Err(RecvTimeoutError::Disconnected) => {
                    let _ = send(&[0xe0, 0]);
                    let _ = s.Close();
                    return Ok(true);
                }
                Err(RecvTimeoutError::Timeout) => (),
            }
            if heard.elapsed() > DEAF {
                return Ok(false);
            }
            if pinged.elapsed() > PING {
                send(&[0xc0, 0])?;
                pinged = Instant::now();
            }
        }
    }
    fn hear(&self, sealed: Option<&[u8]>) {
        let now = Instant::now();
        let Some(v) = sealed.and_then(|b| self.key.open(b)).and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { return };
        let (Some(who), Some(n)) = (v["i"].as_str().filter(|w| w.len() == 16), v["n"].as_u64()) else { return };
        if who == self.me {
            return;
        }
        let mut last = self.last.lock().unwrap();
        // Nobody has so many friends.
        if last.len() > 200 || last.get(who).is_some_and(|l| *l >= n) {
            return;
        }
        last.insert(who.to_owned(), n);
        drop(last);
        let who = who.to_owned();
        (self.tell)(News::Said(who, v, now));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn codes_are_found_again() {
        let c = code();
        assert_eq!(c.len(), 20);
        assert_eq!(read(&c).as_ref(), Some(&c));
        assert_eq!(read(&format!("Listen with me: {}. Paste it", c.to_uppercase())), Some(c.clone()));
        assert_eq!(read("https://x/rusty-music rusty-abcd-efgh-jkmn"), Some("rusty-abcd-efgh-jkmn".into()));
        assert_eq!(read("rusty-abcdefghjkmn").as_deref(), Some("rusty-abcd-efgh-jkmn"));
        for no in ["", "rusty play", "rusty-abcd-efgh", "rusty-abcd-efgh-jkmnp", "rusty-abcd-efgh-jkml"] {
            assert_eq!(read(no), None, "{no}");
        }
        assert_ne!(code(), c);
    }
    #[test]
    fn only_who_has_the_code_can_read() {
        let ((a, at), (b, there), (c, other)) = (made_of("rusty-abcd-efgh-jkmn").unwrap(), made_of("rusty-abcd-efgh-jkmn").unwrap(), made_of("rusty-abcd-efgh-jkmp").unwrap());
        assert!(at == there && at != other && !at.contains("abcd"));
        let s = a.seal(b"hello").unwrap();
        assert_eq!(b.open(&s).unwrap(), b"hello");
        assert_ne!(a.seal(b"hello").unwrap(), s);
        assert!(c.open(&s).is_none() && b.open(&s[..20]).is_none());
        for i in 0..s.len() {
            let mut bad = s.clone();
            bad[i] ^= 1;
            assert!(b.open(&bad).is_none());
        }
    }
    #[test]
    fn packets() {
        let long = packet(0x30, &[words(b"a/b"), vec![7; 300]].concat());
        assert_eq!(long[1..3], [0b1011_0001, 2]);
        let two = [long.clone(), vec![0xd0, 0]].concat();
        let (kind, body, n) = first(&two).unwrap().unwrap();
        assert_eq!((kind, note(body).unwrap(), n), (0x30, &[7; 300][..], long.len()));
        assert_eq!(first(&two[n..]), Ok(Some((0xd0, &[][..], 2))));
        assert_eq!((first(&long[..200]), first(&[0x30]), first(&[])), (Ok(None), Ok(None), Ok(None)));
        assert!(first(&[0x30, 255, 255, 255, 255]).is_err() && note(&[0, 9, 1]).is_none());
    }
    /// Two meet over the real servers.
    #[test]
    #[ignore = "needs the internet"]
    fn they_meet() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (c, (to, from)) = (code(), channel());
        let enter = |n: usize| {
            let to = Mutex::new(to.clone());
            Room::enter(&c, move |x| drop(to.lock().unwrap().send((n, x)))).unwrap()
        };
        let (mut a, b) = (enter(0), enter(1));
        let begun = Instant::now();
        let mut open = [false; 2];
        while open != [true; 2] {
            if let (n, News::Open(is)) = from.recv_timeout(Duration::from_secs(20)).unwrap() {
                open[n] = is;
            }
        }
        println!("both are there after {:?}", begun.elapsed());
        thread::sleep(Duration::from_secs(4));
        for i in 0..5 {
            let t = Instant::now();
            a.say(json!({"k": "x", "v": i}));
            let came = from.recv_timeout(Duration::from_secs(5)).unwrap();
            let (n, News::Said(who, v, _)) = came else { panic!("{came:?}") };
            assert_eq!((n, &who[..], v["v"].as_i64()), (1, a.me(), Some(i)));
            println!("{:?}", t.elapsed());
            thread::sleep(Duration::from_millis(500));
        }
        // Each came once, though by two ways.
        assert!(from.try_recv().is_err());
        drop(b);
        let (n, News::Said(_, v, _)) = from.recv_timeout(Duration::from_secs(5)).unwrap() else { panic!() };
        assert_eq!((n, v["k"].as_str()), (0, Some("bye")));
    }
}
