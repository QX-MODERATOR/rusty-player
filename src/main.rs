#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod alike;
mod call;
mod color;
mod cover;
mod desk;
mod diary;
mod draw;
mod ear;
mod far;
mod glass;
mod heed;
mod history;
mod hush;
mod inherit;
mod keep;
mod listen;
mod lists;
mod lyrics;
mod music;
mod name;
mod native;
mod online;
mod opus;
mod phone;
mod pin;
mod power;
mod remote;
mod report;
mod room;
mod scribe;
mod search;
mod session;
mod song;
mod sound;
mod suggest;
mod timbre;
mod tray;
mod tube;
mod update;
mod web;
use color::{rgb, Color, Palette};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tao::platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::{
    http::{Request, Response},
    DragDropEvent, WebContext, WebViewBuilder, WebViewBuilderExtWindows,
};

const TYPES: &[(&str, &str)] = &[
    ("mp3", "audio/mpeg"),
    ("wav", "audio/wav"),
    ("m4a", "audio/mp4"),
    ("flac", "audio/flac"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/ogg"),
    ("aac", "audio/aac"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
];
fn kind(path: &Path) -> Option<(&'static str, &'static str)> {
    if let Some((service, _)) = web::of(path) {
        return Some((service, "web"));
    }
    let ext = path.extension()?.to_str()?;
    TYPES.iter().copied().find(|(e, _)| ext.eq_ignore_ascii_case(e))
}
/// The accents to choose from.
const HUES: [u32; 3] = [0xffab69, 0x77dfc7, 0xbdaaff];
fn theme(dark: bool, hex: u32) -> String {
    let p = Palette::new(dark, rgb(hex), 0.62);
    let vars: [(&str, Color); 11] = [
        ("text", p.text),
        ("dim", p.dim),
        ("card", p.card),
        ("track", p.track),
        ("line", p.line),
        ("rim", p.rim),
        ("accent", p.accent),
        ("ink", p.on_accent),
        ("top", p.tint.0),
        ("bottom", p.tint.1),
        ("base", p.solid),
    ];
    vars.iter().map(|(name, c)| format!("--{name}:{}{:02x};", c.hex(), (255. * c.a).round() as u8)).collect()
}
fn page(smoke: bool) -> String {
    let mut styles = String::new();
    for (i, color) in HUES.into_iter().enumerate() {
        let light = theme(false, color);
        styles.push_str(&format!(
            "body{{--hue{i}:#{color:06x}}}body[data-hue='{i}']{{{}}}body[data-hue='{i}'][data-mode=light]{{{light}}}@media(prefers-color-scheme:light){{body[data-hue='{i}'][data-mode=auto]{{{light}}}}}",
            theme(true, color)
        ));
    }
    include_str!("index.html")
        .replace("/*palette*/", &styles)
        .replace("/*styles*/", include_str!("style.css"))
        .replace(
            "/*script*/",
            concat!(
                include_str!("scope.js"),
                "\n",
                include_str!("player.js"),
                "\n",
                include_str!("web.js"),
                "\n",
                include_str!("sound.js"),
                "\n",
                include_str!("menu.js"),
                "\n",
                include_str!("finder.js"),
                "\n",
                include_str!("recall.js"),
                "\n",
                include_str!("lyrics.js"),
                "\n",
                include_str!("toolbar.js"),
                "\n",
                include_str!("tune.js"),
                "\n",
                include_str!("desktop.js"),
                "\n",
                include_str!("news.js")
            ),
        )
        .replace("/*test*/", if smoke { "window.rustySmoke=true;" } else { "" })
}
/// The page with the record on the desktop.
fn desk_page() -> String {
    let page = include_str!("desk.html").replace("/*script*/", include_str!("desk.js"));
    if desk::left() {
        page.replace("<html lang=\"en\">", "<html lang=\"en\" class=\"left\">")
    } else {
        page
    }
}
/// Look for songs, then for their pictures. Whoever asked knows by the number whether it is still wanted.
fn look_for(tell: tao::event_loop::EventLoopProxy<Action>, turn: u32, words: String) {
    std::thread::spawn(move || {
        let all = music::find(&words).unwrap_or_else(|e| {
            eprintln!("Cannot look for songs {e}");
            vec![]
        });
        let _ = tell.send_event(Action::Tunes(turn, all.clone()));
        for (i, k) in all.into_iter().enumerate() {
            let tell = tell.clone();
            std::thread::spawn(move || music::art(&k).map(|b| tell.send_event(Action::TuneArt(turn, i, b))));
        }
    });
}
/// The same for a name that was spoken. The first one is played, so nobody waits for pictures.
fn look_for_heard(tell: tao::event_loop::EventLoopProxy<Action>, name: String) {
    std::thread::spawn(move || {
        let song = music::heard(&name).inspect_err(|e| eprintln!("Cannot look for what was said {e}")).unwrap_or_default();
        let _ = tell.send_event(Action::Meant(name, song.map(Box::new)));
    });
}
/// The songs of a radio, for whoever asked with this number.
fn tune_in(tell: tao::event_loop::EventLoopProxy<Action>, turn: u32, seed: music::Seed) {
    std::thread::spawn(move || {
        let dice = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_millis() as usize);
        let all = music::station(&seed, dice).inspect_err(|e| eprintln!("No radio {e}")).unwrap_or_default();
        let _ = tell.send_event(Action::Radio(turn, all));
    });
}
/// The cover of one song of the queue, by its address.
fn cover_at(route: &str, files: &Mutex<Vec<PathBuf>>, covers: &Covers) -> Option<Reply> {
    let index = route.strip_prefix("/cover/")?.parse::<usize>().ok()?;
    let Some(path) = files.lock().unwrap().get(index).cloned() else { return Some(fail(404)) };
    let a = art(covers, path);
    Some(Response::builder().header("Content-Type", a.mime).header("Cache-Control", "no-store").body(Cow::Owned(a.bytes.to_vec())).unwrap())
}
/// How often to see whether the window is covered.
const LOOK: Duration = Duration::from_secs(1);
/// The same while the record is above the windows, whose buttons it has to keep clear of.
const QUICK: Duration = Duration::from_millis(150);
type Reply = Response<Cow<'static, [u8]>>;
fn fail(status: u16) -> Reply {
    Response::builder().status(status).body(Cow::Owned(vec![])).unwrap()
}
fn bounds(raw: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = raw.strip_prefix("bytes=")?.split_once('-')?;
    let last = size.checked_sub(1)?;
    let start = if a.is_empty() { size.saturating_sub(b.parse().ok()?) } else { a.parse().ok()? };
    let end = if a.is_empty() || b.is_empty() { last } else { last.min(b.parse().ok()?) };
    (start <= end).then_some((start, end.min(start.saturating_add(2 * 1024 * 1024 - 1))))
}
fn stream(path: &Path, req: &Request<Vec<u8>>) -> io::Result<Reply> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut res = Response::builder().header("Accept-Ranges", "bytes").header("Content-Type", kind(path).unwrap().1).header("Cache-Control", "no-store");
    let count = if let Some(raw) = req.headers().get("Range") {
        let Some((start, end)) = bounds(raw.to_str().unwrap_or(""), size) else { return Ok(res.status(416).header("Content-Range", format!("bytes */{size}")).body(Cow::Owned(vec![])).unwrap()) };
        file.seek(SeekFrom::Start(start))?;
        res = res.status(206).header("Content-Range", format!("bytes {start}-{end}/{size}"));
        end - start + 1
    } else {
        size
    };
    let mut data = vec![];
    if req.method() != "HEAD" {
        if count > 32 * 1024 * 1024 {
            return Ok(fail(413));
        }
        file.take(count).read_to_end(&mut data)?;
    }
    Ok(res.header("Content-Length", count).body(Cow::Owned(data)).unwrap())
}
fn scan_folder(root: PathBuf) -> Vec<PathBuf> {
    let mut stack = vec![root];
    let mut files = vec![];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            use std::os::windows::fs::MetadataExt;
            // Avoid following junctions or symbolic links into other trees.
            if meta.file_attributes() & 0x400 != 0 {
                continue;
            }
            if meta.is_dir() {
                stack.push(entry.path())
            } else if meta.is_file() && kind(&entry.path()).is_some() {
                files.push(entry.path())
            }
        }
    }
    files.sort();
    files
}
/// The song that is on, and how far it is.
#[derive(serde::Serialize, serde::Deserialize)]
struct Place {
    path: PathBuf,
    at: f64,
}
/// The covers asked for last: the window and Windows want the same one.
type Covers = Arc<(PathBuf, Mutex<Option<(PathBuf, cover::Art)>>)>;
fn art(covers: &Covers, path: PathBuf) -> cover::Art {
    let mut last = covers.1.lock().unwrap();
    match &*last {
        Some((p, a)) if *p == path => a.clone(),
        _ => {
            let art = cover::own(&path).or_else(|| online::kept(&covers.0, &path)).unwrap_or_else(|| cover::drawn_for(&path));
            last.insert((path, art)).1.clone()
        }
    }
}
enum Action {
    /// Windows has opened a video.
    Film,
    Scanned(Vec<PathBuf>),
    Transport(String),
    Message(String),
    Add(Vec<PathBuf>),
    /// What AcoustID says about a song, or why it could not be asked.
    Heard(PathBuf, Result<Option<(String, String)>, String>),
    /// This song has another cover now.
    Cover(PathBuf),
    /// Folders looked through and songs found until now.
    Searching(usize, usize),
    Searched(Arc<search::Search>, Vec<PathBuf>, Duration),
    /// The songs in the history of one of these people, or why it cannot be read.
    Recalled(Vec<(String, String)>, String, Result<history::Findings, String>),
    /// What YouTube says about one of them: whether it is a song.
    Checked(usize, Option<bool>),
    CheckedAll,
    /// The video that has this song of Spotify.
    Whole(usize, Option<String>),
    /// The song behind a link.
    Linked(Option<PathBuf>),
    /// The words of a song, if they were found.
    Words(PathBuf, Option<String>),
    /// Somebody opened the program again, perhaps with files.
    Open(Vec<PathBuf>),
    /// What was chosen beside the clock.
    Tray(&'static str),
    /// What Whisper has heard of a song until now.
    Written(PathBuf, String),
    /// It is laid down, and can be used.
    Writes,
    /// This song is here now, without the internet, or why it is not.
    Kept(PathBuf, Option<String>),
    /// What the sound of the native player does.
    Sound(sound::Heard),
    /// A few words for the user.
    Say(String),
    /// The songs of a list that a link leads to, with its name.
    Listed(Option<(String, Vec<PathBuf>)>),
    /// What others do who listen together, the way to them, and the number of a song for them.
    Room(room::News),
    Entered(Option<Box<room::Room>>, String, bool),
    Same(String, Option<String>),
    /// It is nearly morning.
    Dawn,
    /// What a whole file looks like, and how much louder it has to be.
    Studied(PathBuf, sound::Study),
    /// A cover as pixels, so many on each side.
    Picture(PathBuf, u32, Vec<u8>),
    /// Somebody wants this song.
    Play(String),
    /// The newest version, if it is newer than this one, or that nobody could say.
    News(Result<Option<update::Release>, String>),
    /// It is in place, or why it is not.
    Fetched(Result<(), String>),
    /// Whether the taskbar has a button for the player now.
    Pinned(bool),
    /// What was found for the words somebody wrote, and which time that was.
    Tunes(u32, Vec<music::Known>),
    /// Songs for the radio.
    Radio(u32, Vec<music::Known>),
    /// What was found for a name that was spoken.
    Meant(String, Option<Box<music::Known>>),
    /// The picture of one of them.
    TuneArt(u32, usize, Vec<u8>),
    /// Try to pin, with so many tries left.
    Pin(u32),
    /// The screen is ready for another picture.
    Frame,
    /// Another window came to the front.
    Look,
    /// Something else is behind the record.
    Shades,
    /// What the pointer does to the record on the desktop, and how far the wheel was turned.
    Hand(&'static str, i32),
    /// What a phone wants.
    Phone(phone::Order),
    /// What somebody said to it.
    Call(call::Told),
    /// Where that record can be touched.
    Reach(Vec<[f64; 5]>),
}
/// Nobody sees what a program with a window prints, so it says in a box why it cannot open.
fn main() {
    let why = match std::panic::catch_unwind(start) {
        Ok(Ok(())) => return,
        Ok(Err(e)) => e.to_string(),
        Err(_) => "It stopped while it was opening.".into(),
    };
    eprintln!("{why}");
    if cfg!(not(debug_assertions)) || std::env::var_os("RUSTY_TEN").is_some() {
        report::tell(&why);
    }
    std::process::exit(1);
}
fn start() -> Result<(), Box<dyn std::error::Error>> {
    let mut args: Vec<_> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if args.first() == Some(&PathBuf::from("--version")) {
        // Those that came before it do not know the second word.
        println!("{}{}", env!("CARGO_PKG_VERSION"), if args.get(1) == Some(&PathBuf::from("native")) { " native" } else { "" });
        return Ok(());
    }
    // Makes the edition that brings Whisper: a folder, and what the new file is called.
    if let [what, folder, out] = &args[..] {
        if what.as_os_str() == "--pack" {
            return scribe::pack(&std::env::current_exe()?, folder, out);
        }
    }
    // The player with a page is the one of before. It is there for a while, for those who ask for it.
    let paged = args.first().is_some_and(|a| ["--page", "--smoke", "--smoke-window"].iter().any(|p| a.as_os_str() == *p));
    if !paged {
        if args.first() == Some(&PathBuf::from("--native")) {
            args.remove(0);
        }
        // Files called like this had both beside each other, and may be pinned under their own name.
        let named = std::env::current_exe().is_ok_and(|e| e.file_stem().is_some_and(|n| n.to_string_lossy().contains("Native")));
        let own = PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?).join("Rusty Player Native");
        return native::run(own, args, if named { pin::NATIVE } else { pin::PLAYER });
    }
    if args.first() == Some(&PathBuf::from("--page")) {
        args.remove(0);
    }
    // One that was out of the way stays there after an update.
    let (small, behind, away) = update::follows(&mut args);
    pin::name(pin::PLAYER);
    update::clean();
    let check_window = cfg!(debug_assertions) && args.first() == Some(&PathBuf::from("--smoke-window"));
    let smoke = check_window || cfg!(debug_assertions) && args.first() == Some(&PathBuf::from("--smoke"));
    let dir = if smoke {
        std::env::temp_dir().join(format!("rusty-test-{}", std::process::id()))
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").ok_or("Missing LOCALAPPDATA")?).join("Rusty Player")
    };
    let wanted = (args.first() == Some(&PathBuf::from("--play"))).then(|| args.get(1).map_or(String::new(), |id| id.to_string_lossy().into_owned()));
    if wanted.as_ref().is_some_and(|id| remote::ask(&dir, id)) {
        return Ok(());
    }
    let exe = std::env::current_exe()?;
    let brings = !smoke && scribe::brings(&exe, &dir);
    if !smoke && wanted.is_none() && remote::open(&dir, &args) {
        // The one that is open finds it there.
        if brings {
            scribe::unpack(&exe, &dir)?;
        }
        return Ok(());
    }
    fs::create_dir_all(&dir)?;
    let saved = dir.join("queue.json");
    let mut paths: Vec<PathBuf> = fs::read(&saved).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
    paths.retain(|p| kind(p).is_some());
    let mut pending: Option<Vec<PathBuf>> = Some(match &wanted {
        Some(id) => paths.iter().find(|p| remote::is(p, id)).cloned().into_iter().collect(),
        None => args.into_iter().skip(smoke as usize).collect(),
    });
    let place = dir.join("place.json");
    // The search for songs that is under way, and what the last one found.
    let mut hunt: Option<Arc<search::Search>> = None;
    let mut treasure: Vec<(PathBuf, Vec<PathBuf>)> = vec![];
    // Songs from the history of Chrome that are shown, and a number for each time they are.
    let mut memories: Vec<history::Found> = vec![];
    history::clear(&dir);
    let asking = Arc::new(AtomicUsize::new(0));
    // What was heard, for suggestions.
    let counted = dir.join("plays.json");
    let mut plays = suggest::Plays::load(&counted);
    let files = Arc::new(Mutex::new(paths.clone()));
    let registry = files.clone();
    let covers: Covers = Arc::new((dir.join("covers"), Mutex::default()));
    let shown = covers.clone();
    let events = EventLoopBuilder::<Action>::with_user_event().build();
    let scanner = events.create_proxy();
    let found = events.create_proxy();
    let finder = online::worker(covers.0.clone(), move |song| drop(found.send_event(Action::Cover(song))));
    let (sheets, singer) = (dir.join("lyrics"), events.create_proxy());
    let ipc = events.create_proxy();
    let dropper = events.create_proxy();
    if let Err(e) = remote::listen(&dir, events.create_proxy()) {
        eprintln!("Nobody can ask for songs {e}");
    }
    let logo = tao::window::Icon::from_resource(1, None).ok();
    if smoke {
        assert!(logo.is_some(), "Missing application icon");
    }
    let window = WindowBuilder::new()
        .with_decorations(false)
        .with_transparent(true)
        .with_undecorated_shadow(false)
        .with_no_redirection_bitmap(true)
        .with_taskbar_icon(logo.clone())
        .with_window_icon(logo)
        .with_title("Rusty Music")
        .with_inner_size(if smoke { LogicalSize::new(440., 540.) } else { LogicalSize::new(960., 560.) })
        .with_min_inner_size(LogicalSize::new(440., 460.))
        .with_visible((check_window || !smoke) && !away)
        .with_focused(!small && !behind)
        .build(&events)?;
    if small {
        window.set_minimized(true);
    }
    // Glass behind the transparent page. Without it the page is solid, but has the same shape.
    let glass = glass::Glass::new(window.hwnd()).inspect_err(|e| eprintln!("No glass {e}")).ok();
    let fit = move |window: &tao::window::Window| {
        if let Some(g) = &glass {
            let _ = g.fit(window.inner_size(), window.scale_factor(), window.is_maximized());
        }
        glass.is_some()
    };
    let acrylic = fit(&window);
    if smoke {
        println!("Glass available {acrylic}");
    }
    let mut session = session::Session::attach(window.hwnd(), events.create_proxy()).map_err(|e| eprintln!("Windows media controls unavailable {e}")).ok();
    let mut context = WebContext::new(Some(dir.join("WebView")));
    // Both pages share one browser, so it has to be asked for in the same way.
    let native = session.is_some();
    let arguments = "--disable-features=HardwareMediaKeyHandling,msWebOOUI,msPdfOOUI --autoplay-policy=no-user-gesture-required";
    let builder = WebViewBuilder::new_with_web_context(&mut context);
    // Keep one hardware-key owner. If native transport is unavailable, leave
    // Chromium's media controls enabled and use the page's Media Session API.
    let builder = if native { builder.with_additional_browser_args(arguments) } else { builder };
    let view = builder
        .with_transparent(true)
        .with_initialization_script(format!("window.nativeGlass={acrylic};"))
        .with_custom_protocol("rusty".into(), move |_, req| {
            let route = req.uri().path();
            if route == "/toolbar.png" {
                return Response::builder().header("Content-Type", "image/png").body(Cow::Borrowed(&include_bytes!("../assets/toolbar.png")[..])).unwrap();
            }
            if route == "/" {
                return Response::builder().header("Content-Type", "text/html; charset=utf-8").body(Cow::Owned(page(smoke).into_bytes())).unwrap();
            }
            if let Some(reply) = cover_at(route, &registry, &shown) {
                return reply;
            }
            let Some(index) = route.strip_prefix("/track/").and_then(|n| n.parse::<usize>().ok()) else { return fail(404) };
            let path = registry.lock().unwrap().get(index).cloned();
            path.and_then(|p| stream(&p, &req).ok()).unwrap_or_else(|| fail(404))
        })
        .with_drag_drop_handler(move |event| {
            if let DragDropEvent::Drop { paths, .. } = event {
                let _ = dropper.send_event(Action::Add(paths));
            }
            true
        })
        // What the players of YouTube and Spotify want to open goes to the browser.
        .with_new_window_req_handler(|url, _| {
            if url.starts_with("https://") {
                let _ = song::browse(&url);
            }
            wry::NewWindowResponse::Deny
        })
        .with_ipc_handler(move |req| {
            // Only this page has a say, not what it shows of others.
            if req.uri().host() != Some("rusty.localhost") {
                return;
            }
            let _ = ipc.send_event(Action::Message(req.into_body()));
        })
        .with_url("rusty://localhost/")
        .build(&window)?;
    // A window that is covered or minimized has nothing to draw.
    let (mut look_at, mut seen, mut small) = (Instant::now() + LOOK, true, false);
    // The new version that was announced.
    let mut news: Option<update::Release> = None;
    let teller = events.create_proxy();
    // The record on the desktop: whether it is wanted.
    let mut wants_desk = false;
    // Whether it is above the other windows, and takes clicks there.
    let (mut over, mut hands) = (false, true);
    let mut record: Option<desk::Desk<wry::WebView>> = None;
    // Whether it goes on when its window is closed, and its icon beside the clock while it does.
    let mut stays = !smoke;
    let mut icon = away.then(|| tray::Tray::new(events.create_proxy()).inspect_err(|e| eprintln!("No icon beside the clock {e}")).ok()).flatten();
    let scribe = scribe::Scribe::default();
    if brings {
        let (tell, dir) = (events.create_proxy(), dir.clone());
        std::thread::spawn(move || match scribe::unpack(&exe, &dir) {
            Ok(()) => drop(tell.send_event(Action::Writes)),
            Err(e) => eprintln!("Cannot unpack Whisper {e}"),
        });
    }
    if !smoke {
        desk::watch(events.create_proxy());
    }
    let (reacher, queue, pictures) = (events.create_proxy(), files.clone(), covers.clone());
    events.run(move |event, target, flow| {
        let look_now = look_at <= Instant::now();
        if look_now {
            look_at = Instant::now() + if over && wants_desk { QUICK } else { LOOK };
            let now = remote::in_sight(window.hwnd());
            if now != seen {
                seen = now;
                let _ = view.evaluate_script(&format!("window.setSeen?.({now})"));
            }
        }
        if wants_desk && look_now {
            if record.is_none() {
                let made = desk::Desk::new(target, over, hands, |window| {
                    let (reacher, queue, pictures) = (reacher.clone(), queue.clone(), pictures.clone());
                    let builder = WebViewBuilder::new_with_web_context(&mut context);
                    let builder = if native { builder.with_additional_browser_args(arguments) } else { builder };
                    builder
                        .with_transparent(true)
                        .with_focused(false)
                        .with_custom_protocol("rusty".into(), move |_, req| match req.uri().path() {
                            "/desk" => Response::builder().header("Content-Type", "text/html; charset=utf-8").body(Cow::Owned(desk_page().into_bytes())).unwrap(),
                            route => cover_at(route, &queue, &pictures).unwrap_or_else(|| fail(404)),
                        })
                        .with_new_window_req_handler(|_, _| wry::NewWindowResponse::Deny)
                        .with_ipc_handler(move |req| {
                            if let Some(boxes) = req.body().strip_prefix("reach:").and_then(|b| serde_json::from_str(b).ok()) {
                                let _ = reacher.send_event(Action::Reach(boxes));
                            }
                        })
                        .with_url("rusty://localhost/desk")
                        .build(window)
                });
                match made {
                    Ok(d) => record = Some(d),
                    Err(e) => {
                        eprintln!("No record on the desktop {e}");
                        wants_desk = false;
                    }
                }
            }
            if let Some(d) = &mut record {
                if let Some(seen) = d.look() {
                    let _ = d.view.evaluate_script(&format!("setSeen({seen})"));
                }
            }
        }
        *flow = if small && !wants_desk { ControlFlow::Wait } else { ControlFlow::WaitUntil(look_at) };
        let mut scanned = false;
        let mut added = vec![];
        let mut changed = false;
        let mut play = false;
        match event {
            // The record closes with the player and not by itself.
            Event::WindowEvent { window_id, .. } if window_id != window.id() => return,
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                // The page first writes down where the song is.
                let _ = view.evaluate_script("$(\"closeWindow\").click()");
                return;
            }
            Event::LoopDestroyed => {
                icon = None;
                scribe.stop();
                return;
            }
            Event::UserEvent(Action::Tray(what)) if what != "open" => {
                if what == "quit" {
                    let _ = view.evaluate_script("quit()");
                    // Even if the page does not answer.
                    let late = teller.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_secs(1));
                        let _ = late.send_event(Action::Message("window:quit".into()));
                    });
                } else {
                    let _ = view.evaluate_script(&format!("$({}).click()", json!(what)));
                }
                return;
            }
            Event::WindowEvent { event: WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. }, .. } => {
                fit(&window);
                if window.is_minimized() != small {
                    small = !small;
                    use wry::{MemoryUsageLevel::*, WebViewExtWindows};
                    let _ = view.set_memory_usage_level(if small { Low } else { Normal });
                    // Look again at once.
                    look_at = Instant::now();
                    *flow = ControlFlow::WaitUntil(look_at);
                }
                let _ = view.evaluate_script(&format!("window.setMaximized?.({})", window.is_maximized()));
                return;
            }
            Event::UserEvent(Action::Transport(cmd)) => {
                let _ = view.evaluate_script(&format!("transport({})", json!(cmd)));
                return;
            }
            Event::UserEvent(Action::News(what)) => {
                let _ = match what {
                    Ok(new) => {
                        news = new;
                        view.evaluate_script(&format!("newsCame({})", json!(news.as_ref().map(|r| json!({"version":r.version,"notes":r.notes})))))
                    }
                    Err(e) => view.evaluate_script(&format!("newsCame(null,{})", json!(e))),
                };
                return;
            }
            Event::UserEvent(Action::Fetched(done)) => {
                let _ = match done {
                    Ok(()) => view.evaluate_script("newsReady()"),
                    Err(e) => view.evaluate_script(&format!("newsFailed({})", json!(e))),
                };
                return;
            }
            Event::UserEvent(Action::Pin(tries)) => {
                window.set_focus();
                if !pin::ready() && tries > 0 {
                    let again = teller.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(pin::PAUSE);
                        let _ = again.send_event(Action::Pin(tries - 1));
                    });
                } else if let Err(e) = pin::ask(teller.clone()) {
                    eprintln!("Not pinned {e}");
                    let _ = view.evaluate_script("pinned(null)");
                }
                return;
            }
            Event::UserEvent(Action::Pinned(is)) => {
                let _ = view.evaluate_script(&format!("pinned({is})"));
                return;
            }
            Event::UserEvent(Action::Look) => {
                // Windows puts the others in their places first.
                look_at = Instant::now() + Duration::from_millis(60);
                *flow = ControlFlow::WaitUntil(look_at);
                return;
            }
            Event::UserEvent(Action::Shades) => {
                if let Some(d) = &mut record {
                    d.shades();
                }
                return;
            }
            Event::UserEvent(Action::Hand(what, by)) => {
                if let Some(d) = &record {
                    let ((x, y), k) = (desk::pointer(), d.scale());
                    let _ = d.view.evaluate_script(&format!("touch?.('{what}',{},{},{by})", x as f64 / k, y as f64 / k));
                }
                return;
            }
            Event::UserEvent(Action::Reach(boxes)) => {
                if let Some(d) = &mut record {
                    d.reach(boxes);
                }
                return;
            }
            Event::UserEvent(Action::Play(id)) => {
                let path = paths.iter().find(|p| remote::is(p, &id));
                let n = path.and_then(|p| files.lock().unwrap().iter().position(|f| f == p));
                let _ = view.evaluate_script(&format!("playTrack({})", json!(n)));
                return;
            }
            Event::UserEvent(Action::Written(path, words)) => {
                let id = files.lock().unwrap().iter().position(|f| *f == path);
                let _ = view.evaluate_script(&format!("lyricsCame({},{},true)", json!(id), json!(words)));
                return;
            }
            Event::UserEvent(Action::Writes) => {
                let _ = view.evaluate_script("mayWrite(true)");
                return;
            }
            Event::UserEvent(Action::Words(path, words)) => {
                let id = files.lock().unwrap().iter().position(|f| *f == path);
                let _ = view.evaluate_script(&format!("lyricsCame({},{})", json!(id), json!(words)));
                return;
            }
            Event::UserEvent(Action::Heard(path, what)) => {
                let id = files.lock().unwrap().iter().position(|f| *f == path);
                let (Some(id), true) = (id, paths.contains(&path)) else { return };
                let _ = match what {
                    Ok(Some((title, artist))) => view.evaluate_script(&format!("heard({id},{},{})", json!(title), json!(artist))),
                    Ok(None) => view.evaluate_script("notice('Nobody knows this recording')"),
                    Err(e) => view.evaluate_script(&format!("notice({})", json!(e))),
                };
                return;
            }
            Event::UserEvent(Action::Cover(path)) => {
                covers.1.lock().unwrap().take();
                let id = files.lock().unwrap().iter().position(|f| *f == path);
                if let Some(id) = id {
                    let found = online::has(&covers.0, &path);
                    if let Some(Err(e)) = session.as_mut().map(|s| s.recover(id, art(&covers, path))) {
                        eprintln!("Cover unavailable {e}");
                    }
                    let _ = view.evaluate_script(&format!("newCover({id},{found})"));
                }
                return;
            }
            Event::UserEvent(Action::Searching(folders, songs)) => {
                let _ = view.evaluate_script(&format!("searchAt({folders},{songs})"));
                return;
            }
            Event::UserEvent(Action::Searched(which, songs, time)) => {
                // An older search has nothing to say any more.
                if !hunt.as_ref().is_some_and(|h| Arc::ptr_eq(h, &which)) {
                    return;
                }
                hunt = None;
                let all = songs.len();
                treasure = search::by_folder(songs, &paths);
                let groups: Vec<_> = treasure
                    .iter()
                    .map(|(dir, songs)| json!({"path":dir.to_string_lossy(),"count":songs.len(),"some":songs.iter().take(4).map(|s| remote::names(s).0).collect::<Vec<_>>()}))
                    .collect();
                let known = all - treasure.iter().map(|g| g.1.len()).sum::<usize>();
                let _ = view.evaluate_script(&format!("searchDone({},{known},{})", json!(groups), time.as_secs_f32()));
                return;
            }
            Event::UserEvent(Action::Scanned(p)) => {
                scanned = true;
                let _ = view.evaluate_script(&format!("scanDone({})", p.len()));
                if p.is_empty() {
                    return;
                }
                added = p;
            }
            Event::UserEvent(Action::Add(p)) => added = p,
            Event::UserEvent(what @ (Action::Open(_) | Action::Tray(_))) => {
                window.set_visible(true);
                window.set_minimized(false);
                window.set_focus();
                icon = None;
                look_at = Instant::now();
                *flow = ControlFlow::WaitUntil(look_at);
                let Action::Open(files) = what else { return };
                if files.is_empty() {
                    return;
                }
                (added, play) = (files, true);
            }
            Event::UserEvent(Action::Recalled(people, who, what)) => {
                let _ = match what {
                    Ok(f) => {
                        let numbers = files.lock().unwrap();
                        let mine: std::collections::HashMap<_, _> = paths.iter().filter_map(|p| Some((remote::id(p), numbers.iter().position(|f| f == p)?))).collect();
                        memories = f.songs;
                        let songs: Vec<_> = memories
                            .iter()
                            .map(|s| {
                                let (title, artist) = remote::names(&s.path);
                                // Its number in the queue.
                                let have = mine.get(&remote::id(&s.path));
                                json!({"title":title,"artist":artist,"from":kind(&s.path).map(|k| k.0),"plays":s.plays,"sure":s.verdict==history::Verdict::Song,"have":have})
                            })
                            .collect();
                        view.evaluate_script(&format!("recalled({})", json!({"people":people,"who":who,"songs":songs,"videos":f.videos,"reels":f.reels})))
                    }
                    Err(e) => view.evaluate_script(&format!("recallFailed({})", json!(e))),
                };
                return;
            }
            Event::UserEvent(Action::Checked(i, music)) => {
                let _ = view.evaluate_script(&format!("recallChecked({i},{})", json!(music)));
                return;
            }
            Event::UserEvent(Action::CheckedAll) => {
                let _ = view.evaluate_script("recallCheckedAll()");
                return;
            }
            Event::UserEvent(Action::Whole(id, video)) => {
                let _ = view.evaluate_script(&format!("wholeSong({id},{})", json!(video)));
                return;
            }
            Event::UserEvent(Action::Tunes(turn, all)) => {
                let all: Vec<_> = all.iter().map(|k| json!({"id":k.id,"title":k.title,"artist":k.artist,"long":k.long})).collect();
                let _ = view.evaluate_script(&format!("tunesCame({turn},{})", json!(all)));
                return;
            }
            Event::UserEvent(Action::TuneArt(turn, i, bytes)) => {
                use base64::Engine;
                let _ = view.evaluate_script(&format!("tuneArt({turn},{i},\"{}\")", base64::prelude::BASE64_STANDARD.encode(bytes)));
                return;
            }
            Event::UserEvent(Action::Linked(song)) => {
                let Some(song) = song else {
                    let _ = view.evaluate_script("notice('Nothing was found')");
                    return;
                };
                (added, play) = (vec![song], true);
            }
            Event::UserEvent(Action::Message(s)) => match s.as_str() {
                "ready" if check_window => {
                    assert!(!window.is_decorated());
                    view.evaluate_script(
                        r#"
 const clickControl=id=>{
   const b=document.getElementById(id);
   const rect=b.getBoundingClientRect();
   if(!rect.width||rect.right>innerWidth||!b.contains(document.elementFromPoint(rect.x+rect.width/2,rect.y+rect.height/2)))throw Error(id+" inaccessible");
   b.click();
 };
 setTimeout(()=>clickControl("maximize"),250);
 setTimeout(()=>{if(!$("maximize").title.includes("Restore"))throw Error("Restore icon missing");clickControl("maximize")},700);
 setTimeout(()=>clickControl("minimize"),1100);
 setTimeout(()=>clickControl("closeWindow"),1600);
 "#,
                    )
                    .unwrap();
                    return;
                }
                _ if s.starts_with("caption:") => {
                    let caption = &s[8..];
                    let title = if caption.is_empty() { "Rusty Music".to_owned() } else { format!("{caption} | Rusty Music") };
                    window.set_title(&title);
                    if smoke {
                        println!("Window caption: {title}");
                    }
                    return;
                }
                "window:stays" | "window:goes" => {
                    stays = s == "window:stays" && !smoke;
                    return;
                }
                "window:close" | "window:close:tell" if stays => {
                    if icon.is_none() {
                        icon = tray::Tray::new(teller.clone()).inspect_err(|e| eprintln!("No icon beside the clock {e}")).ok();
                    }
                    // It comes back when the program is opened again, so it may go even without an icon.
                    window.set_visible(false);
                    if let (Some(icon), true) = (&icon, s.ends_with(":tell")) {
                        icon.explain();
                    }
                    look_at = Instant::now();
                    *flow = ControlFlow::WaitUntil(look_at);
                    return;
                }
                "window:close" | "window:close:tell" | "window:quit" => {
                    if check_window {
                        println!("test:close received");
                    }
                    *flow = ControlFlow::Exit;
                    return;
                }
                "window:minimize" => {
                    window.set_minimized(true);
                    if check_window {
                        assert!(window.is_minimized());
                        println!("test:minimized");
                        window.set_minimized(false);
                    }
                    return;
                }
                "window:maximize" => {
                    let maximize = !window.is_maximized();
                    window.set_maximized(maximize);
                    if check_window {
                        assert_eq!(window.is_maximized(), maximize);
                        println!("test:maximized {maximize}");
                    }
                    return;
                }
                "window:drag" => {
                    let _ = window.drag_window();
                    return;
                }
                _ if s.starts_with("resize:") => {
                    use tao::window::ResizeDirection::*;
                    let direction = match &s[7..] {
                        "n" => North,
                        "ne" => NorthEast,
                        "nw" => NorthWest,
                        "s" => South,
                        "se" => SouthEast,
                        "sw" => SouthWest,
                        "e" => East,
                        "w" => West,
                        _ => return,
                    };
                    if !window.is_maximized() {
                        let _ = window.drag_resize_window(direction);
                    }
                    return;
                }
                _ if s.starts_with("rename:") => {
                    let Some((id, name)) = s[7..].split_once(':').and_then(|(i, n)| Some((i.parse::<usize>().ok()?, n))) else { return };
                    let Some(old) = files.lock().unwrap().get(id).cloned() else { return };
                    let renamed = match web::of(&old) {
                        Some((service, id)) => Ok(web::path(service, id, name)),
                        None => song::rename(&old, name),
                    };
                    match renamed {
                        Ok(new) => {
                            online::follow(&covers.0, &old, &new);
                            // The number of a song stays, so it can go on playing.
                            files.lock().unwrap()[id] = new.clone();
                            paths.iter_mut().filter(|p| **p == old).for_each(|p| *p = new.clone());
                            changed = true;
                        }
                        Err(e) => {
                            let why = match e.kind() {
                                io::ErrorKind::AlreadyExists => "A file with that name is already there",
                                io::ErrorKind::NotFound => "The file is missing",
                                _ => "Windows could not rename the file",
                            };
                            let _ = view.evaluate_script(&format!("renamed=null;notice({})", json!(why)));
                            return;
                        }
                    }
                }
                _ if s.starts_with("song:") => {
                    let Some((what, id)) = s[5..].split_once(':').and_then(|(w, i)| Some((w, i.parse::<usize>().ok()?))) else { return };
                    let Some(path) = files.lock().unwrap().get(id).cloned() else { return };
                    let at = paths.iter().position(|p| *p == path);
                    let link = web::link(&path);
                    if link.is_some() && ["recycle", "reveal", "open", "copyfile", "details"].contains(&what) {
                        return;
                    }
                    let own = window.hwnd();
                    let (title, artist) = remote::names(&path);
                    let name = if artist.is_empty() { title } else { format!("{artist} - {title}") };
                    let done = |r: windows::core::Result<()>, good: &'static str, bad: &'static str| if r.is_ok() { good } else { bad };
                    let say = match what {
                        "first" | "last" => {
                            let Some(at) = at else { return };
                            let p = paths.remove(at);
                            paths.insert(if what == "first" { 0 } else { paths.len() }, p);
                            changed = true;
                            ""
                        }
                        "recycle" if song::recycle(own, &path) => {
                            at.map(|at| paths.remove(at));
                            changed = true;
                            ""
                        }
                        "recycle" => "The file was not removed",
                        "reveal" => done(song::reveal(&path), "", "The file is missing"),
                        "open" => done(song::open_with(&path), "", "Windows could not open the file"),
                        "web" => done(song::find_online(&path), "", "There is no browser to open"),
                        "whole" => {
                            let tell = scanner.clone();
                            // YouTube does not play this one here; the same video would not help.
                            let own = web::of(&path).filter(|w| w.0 == web::YOUTUBE).map_or(String::new(), |w| w.1.to_owned());
                            std::thread::spawn(move || drop(tell.send_event(Action::Whole(id, online::other(&name, &own).ok().flatten()))));
                            return;
                        }
                        "copyfile" => done(song::copy_file(own, &path), "File copied", "The clipboard is busy"),
                        "copypath" => match &link {
                            Some(link) => done(song::copy_text(own, link), "Link copied", "The clipboard is busy"),
                            None => done(song::copy_text(own, &path.to_string_lossy()), "Path copied", "The clipboard is busy"),
                        },
                        "copyname" => done(song::copy_text(own, &name), "Name copied", "The clipboard is busy"),
                        "wrong" => {
                            let gone = online::reject(&covers.0, &path);
                            let _ = scanner.send_event(Action::Cover(path));
                            if gone.is_ok() {
                                "Cover removed"
                            } else {
                                "Could not remove the cover"
                            }
                        }
                        "details" => {
                            let _ = view.evaluate_script(&format!("showDetails({id},{})", song::details(&path)));
                            ""
                        }
                        "cover" => {
                            let art = art(&covers, path.clone());
                            let ending = &art.mime[6..].replace("jpeg", "jpg");
                            match rfd::FileDialog::new().set_parent(&window).add_filter("Picture", &[ending]).set_file_name(format!("{name}.{ending}")).save_file() {
                                Some(to) if fs::write(&to, &*art.bytes).is_ok() => "Cover saved",
                                Some(_) => "Could not save the cover",
                                None => "",
                            }
                        }
                        _ => return,
                    };
                    if !say.is_empty() {
                        let _ = view.evaluate_script(&format!("notice({})", json!(say)));
                    }
                    if !changed {
                        return;
                    }
                }
                _ if s.starts_with("listen:") || s.starts_with("again:") => {
                    let (what, id) = s.split_once(':').unwrap();
                    let path = id.parse::<usize>().ok().and_then(|id| files.lock().unwrap().get(id).cloned());
                    let Some(path) = path.filter(|p| !smoke && (what == "again" || web::of(p).is_none())) else { return };
                    if what == "again" {
                        let _ = finder.send(online::Ask::Again(path));
                    } else if let Some(key) = covers.0.parent().and_then(listen::key) {
                        let tell = scanner.clone();
                        std::thread::spawn(move || {
                            let what = listen::who(&key, &path).map_err(|e| {
                                let e = e.to_string();
                                if e.starts_with("AcoustID") { e } else { "AcoustID could not be reached".into() }
                            });
                            let _ = tell.send_event(Action::Heard(path, what));
                        });
                    }
                    return;
                }
                _ if s.starts_with("find:") => {
                    // One song at once, or a list of them for later.
                    let map = files.lock().unwrap();
                    let ask = match serde_json::from_str(&s[5..]) {
                        Ok(Value::Number(n)) => n.as_u64().and_then(|n| map.get(n as usize).cloned()).map(online::Ask::Now),
                        Ok(Value::Array(l)) => Some(online::Ask::All(l.iter().filter_map(|n| map.get(n.as_u64()? as usize).cloned()).collect())),
                        _ => None,
                    };
                    if let Some(ask) = ask.filter(|_| !smoke) {
                        let _ = finder.send(ask);
                    }
                    return;
                }
                _ if s.starts_with("heard:") => {
                    if let Some(path) = s[6..].parse::<usize>().ok().and_then(|id| files.lock().unwrap().get(id).cloned()).filter(|_| !smoke) {
                        plays.heard(&remote::id(&path), suggest::now());
                        let _ = plays.save(&counted);
                    }
                    return;
                }
                _ if s.starts_with("lyrics:") || s.starts_with("late:") => {
                    // The lines come at the wrong moment here: by how many thousandths of a second to move them.
                    let (by, rest) = match s.strip_prefix("late:").and_then(|r| r.split_once(':')) {
                        Some((by, rest)) => (by.parse::<i64>().ok(), rest),
                        None => (None, s.strip_prefix("lyrics:").unwrap_or_default()),
                    };
                    let mut parts = rest.splitn(2, ':');
                    let song = parts.next().and_then(|n| n.parse::<usize>().ok()).and_then(|id| files.lock().unwrap().get(id).cloned());
                    let long = parts.next().and_then(|d| d.parse::<f64>().ok());
                    if let (false, Some(song), Some(long)) = (smoke, song, long) {
                        let (sheets, singer) = (sheets.clone(), singer.clone());
                        if let Some(by) = by {
                            lyrics::nudge(&sheets, &song, by);
                        }
                        std::thread::spawn(move || match lyrics::bring(&sheets, &song, long) {
                            Ok(words) => drop(singer.send_event(Action::Words(song, words))),
                            Err(e) => {
                                eprintln!("Cannot look for the lyrics {e}");
                                let _ = singer.send_event(Action::Words(song, None));
                            }
                        });
                    }
                    return;
                }
                "scribe:stop" => {
                    scribe.stop();
                    return;
                }
                _ if s.starts_with("scribe:") => {
                    let song = s[7..].parse::<usize>().ok().and_then(|id| files.lock().unwrap().get(id).cloned()).filter(|p| web::of(p).is_none());
                    if let Some(song) = song.filter(|_| !smoke && scribe::ready(&dir)) {
                        let (scribe, dir, tell) = (scribe.clone(), dir.clone(), teller.clone());
                        std::thread::spawn(move || {
                            if let Err(e) = scribe.write(&dir, &song, |words| drop(tell.send_event(Action::Written(song.clone(), words)))) {
                                eprintln!("Cannot write down the lyrics {e}");
                            }
                        });
                    }
                    return;
                }
                "suggest:off" => {
                    plays = suggest::Plays::default();
                    let _ = fs::remove_file(&counted);
                    return;
                }
                _ if s.starts_with("suggest:") => {
                    let map = files.lock().unwrap();
                    let Some(path) = s[8..].parse::<usize>().ok().and_then(|id| map.get(id)) else { return };
                    let Some(on) = paths.iter().position(|p| p == path) else { return };
                    let queue: Vec<_> = paths.iter().map(|p| (remote::id(p), remote::names(p).1)).collect();
                    let songs: Vec<_> = plays.choose(&queue, on, suggest::now()).into_iter().filter_map(|(i, why)| Some((map.iter().position(|f| *f == paths[i])?, why))).collect();
                    let _ = view.evaluate_script(&format!("suggested({},{})", &s[8..], json!(songs)));
                    return;
                }
                _ if s.starts_with("prefs:") => {
                    if let Err(e) = fs::write(dir.join("prefs.json"), &s[6..]) {
                        eprintln!("Cannot keep the settings {e}");
                    }
                    return;
                }
                _ if s.starts_with("place:") => {
                    if let Some((id, at)) = s[6..].split_once(':').and_then(|(i, t)| Some((i.parse::<usize>().ok()?, t.parse::<f64>().ok()?))) {
                        if let Some(path) = files.lock().unwrap().get(id).cloned() {
                            let _ = fs::write(&place, serde_json::to_vec(&Place { path, at }).unwrap());
                        }
                    }
                    return;
                }
                _ if s.starts_with("session:") => {
                    if let (Some(session), Ok(state)) = (&mut session, serde_json::from_str(&s[8..])) {
                        if let Err(e) = session.update(state, |id| files.lock().unwrap().get(id).cloned().map(|p| art(&covers, p))) {
                            eprintln!("Session error {e}");
                        } else if smoke {
                            session.verify().unwrap();
                        }
                    }
                    return;
                }
                "update:look" => {
                    let tell = teller.clone();
                    std::thread::spawn(move || tell.send_event(Action::News(update::look().map_err(|e| e.to_string()))));
                    return;
                }
                "update:fetch" => {
                    let (tell, Some(new)) = (teller.clone(), news.clone()) else { return };
                    std::thread::spawn(move || tell.send_event(Action::Fetched(update::fetch(&new, false).map_err(|e| e.to_string()))));
                    return;
                }
                "update:restart" => {
                    match update::restart(window.is_minimized(), !window.is_focused(), !window.is_visible()) {
                        Ok(()) => *flow = ControlFlow::Exit,
                        Err(e) => drop(view.evaluate_script(&format!("newsFailed({})", json!(e.to_string())))),
                    }
                    return;
                }
                "pin" => {
                    if let Err(e) = pin::enter() {
                        eprintln!("Not in the start menu {e}");
                    }
                    let _ = teller.send_event(Action::Pin(pin::TRIES));
                    return;
                }
                _ if s.starts_with("desk:") => {
                    wants_desk = s != "desk:off" && !smoke;
                    (over, hands) = (s.contains(":over"), s.ends_with(":hands"));
                    record = None;
                    look_at = Instant::now();
                    *flow = ControlFlow::WaitUntil(look_at);
                    return;
                }
                "ready" => {
                    // A new page knows nothing yet.
                    seen = true;
                    let _ = view.evaluate_script(&format!("mayWrite({})", scribe::ready(&dir)));
                    let _ = view.evaluate_script(&format!("youAre({:?})", env!("CARGO_PKG_VERSION")));
                    added = pending.take().unwrap_or_default();
                    if covers.0.parent().and_then(listen::key).is_some() {
                        let _ = view.evaluate_script("canListen=true");
                    }
                    // Whether there is a Chrome, and nothing more, until the user agrees.
                    if !smoke && history::chrome().is_some() {
                        let _ = view.evaluate_script(&format!("offerRecall({})", added.is_empty()));
                    }
                    let last = fs::read(&place).ok().and_then(|b| serde_json::from_slice::<Place>(&b).ok());
                    if let Some((id, at)) = last.and_then(|p| Some((files.lock().unwrap().iter().position(|f| *f == p.path)?, p.at))) {
                        let _ = view.evaluate_script(&format!("lastPlace={{id:{id},at:{at}}}"));
                    }
                }
                "search" | "search:stop" => {
                    if let Some(old) = hunt.take() {
                        old.stop();
                    }
                    if s == "search" && !smoke {
                        let (new, tell) = (Arc::new(search::Search::default()), scanner.clone());
                        hunt = Some(new.clone());
                        std::thread::spawn(move || {
                            let (at, watched, news) = (Instant::now(), new.clone(), tell.clone());
                            // It says how far it is until it has ended.
                            std::thread::spawn(move || {
                                while let Some((folders, songs)) = watched.wait(Duration::from_millis(80)) {
                                    let _ = news.send_event(Action::Searching(folders, songs));
                                }
                            });
                            let songs = new.run(search::drives());
                            let _ = tell.send_event(Action::Searched(new, songs, at.elapsed()));
                        });
                    }
                    return;
                }
                _ if s.starts_with("take:") => {
                    let which: Vec<usize> = serde_json::from_str(&s[5..]).unwrap_or_default();
                    added = std::mem::take(&mut treasure).into_iter().enumerate().filter(|(i, _)| which.contains(i)).flat_map(|(_, g)| g.1).collect();
                    scanned = true;
                    if added.is_empty() {
                        return;
                    }
                }
                _ if s.starts_with("recall:") => {
                    let what = &s[7..];
                    if what == "stop" {
                        asking.fetch_add(1, Ordering::Relaxed);
                        return;
                    }
                    if let Some(list) = what.strip_prefix("take:") {
                        let which: Vec<usize> = serde_json::from_str(list).unwrap_or_default();
                        added = which.iter().filter_map(|i| Some(memories.get(*i)?.path.clone())).collect();
                        // Chrome knows for longer what is liked.
                        for m in which.iter().filter_map(|i| memories.get(*i)) {
                            plays.known(&remote::id(&m.path), m.plays, m.last);
                        }
                        let _ = plays.save(&counted);
                    } else if let Some(i) = what.strip_prefix("play:").and_then(|i| i.parse::<usize>().ok()) {
                        added = memories.get(i).map(|s| s.path.clone()).into_iter().collect();
                        play = true;
                    } else if what == "check" {
                        let turn = asking.fetch_add(1, Ordering::Relaxed) + 1;
                        let (asking, tell) = (asking.clone(), scanner.clone());
                        let open: Vec<(usize, String)> = memories
                            .iter()
                            .enumerate()
                            .filter(|(_, s)| s.verdict == history::Verdict::Unsure)
                            .filter_map(|(i, s)| Some((i, web::of(&s.path)?.1.to_owned())))
                            .take(60)
                            .collect();
                        std::thread::spawn(move || {
                            for (i, id) in open {
                                if asking.load(Ordering::Relaxed) != turn {
                                    return;
                                }
                                // Less than a minute is a reel, whoever made it.
                                let music = online::music(&id).ok().flatten().map(|(music, long)| music && long >= 60);
                                let _ = tell.send_event(Action::Checked(i, music));
                                std::thread::sleep(Duration::from_millis(400));
                            }
                            let _ = tell.send_event(Action::CheckedAll);
                        });
                        return;
                    } else if let Some(who) = what.strip_prefix("read:") {
                        let (who, dir, tell) = (who.to_owned(), dir.clone(), scanner.clone());
                        std::thread::spawn(move || {
                            let Some(chrome) = history::chrome() else { return };
                            let people = history::profiles(&chrome);
                            // Nobody else than those who are in the list.
                            let who = people.iter().find(|p| p.0 == who).or(people.first()).map(|p| p.0.clone());
                            let what = match &who {
                                Some(who) => history::read(&chrome, who, &dir).map_err(|e| {
                                    eprintln!("Cannot read the history {e}");
                                    "Chrome is using its history. Close Chrome and try again.".to_owned()
                                }),
                                None => Err("Chrome has no history on this PC.".to_owned()),
                            };
                            let _ = tell.send_event(Action::Recalled(people, who.unwrap_or_default(), what));
                        });
                        return;
                    }
                    if added.is_empty() {
                        return;
                    }
                }
                _ if s.starts_with("find-tune:") => {
                    if let Some((turn, words)) = s[10..].split_once(':').and_then(|(n, w)| Some((n.parse().ok()?, w.to_owned()))).filter(|_| !smoke) {
                        look_for(scanner.clone(), turn, words);
                    }
                    return;
                }
                _ if s.starts_with("tune:") => {
                    // Its number and its name.
                    let song = s[5..].split_once(':').map(|(id, name)| web::path(web::YOUTUBE, id, name)).filter(|p| web::of(p).is_some());
                    let _ = scanner.send_event(Action::Linked(song));
                    return;
                }
                _ if s.starts_with("link:") => {
                    let song = match web::place(&s[5..]) {
                        Some(web::Place::Video { id, .. }) => Some((web::YOUTUBE, id.to_owned())),
                        Some(web::Place::Track(id)) => Some((web::SPOTIFY, id.to_owned())),
                        _ => None,
                    };
                    let tell = scanner.clone();
                    std::thread::spawn(move || {
                        let song = song.filter(|_| !smoke).and_then(|(service, id)| {
                            let name = online::title_of(service, &id).map_err(|e| eprintln!("Cannot follow the link {e}")).ok()?;
                            Some(web::path(service, &id, &name))
                        });
                        let _ = tell.send_event(Action::Linked(song));
                    });
                    return;
                }
                "folder" => {
                    if let Some(dir) = rfd::FileDialog::new().set_parent(&window).pick_folder() {
                        let sender = scanner.clone();
                        let _ = view.evaluate_script("scanStart()");
                        std::thread::spawn(move || {
                            let _ = sender.send_event(Action::Scanned(scan_folder(dir)));
                        });
                    }
                    return;
                }
                "open" => {
                    let ext: Vec<_> = TYPES.iter().map(|v| v.0).collect();
                    let Some(p) = rfd::FileDialog::new().set_parent(&window).add_filter("Media", &ext).pick_files() else { return };
                    added = p
                }
                "clear" => {
                    paths.clear();
                    changed = true
                }
                _ if smoke && s.starts_with("test:") => {
                    println!("{s}");
                    *flow = ControlFlow::Exit;
                    return;
                }
                _ => {
                    let Some(i) = s.strip_prefix("remove:").and_then(|n| n.parse::<usize>().ok()).filter(|i| *i < paths.len()) else { return };
                    paths.remove(i);
                    changed = true
                }
            },
            _ => return,
        }
        let importing = !added.is_empty();
        let mut selected = None;
        let mut map = files.lock().unwrap();
        use std::collections::{HashMap, HashSet};
        let mut active: HashSet<_> = paths.iter().cloned().collect();
        let mut ids: HashMap<_, _> = map.iter().cloned().enumerate().map(|(i, p)| (p, i)).collect();
        for p in added {
            let online = web::of(&p).is_some();
            let Ok(p) = (if online { Ok(p) } else { std::path::absolute(p) }) else { continue };
            if kind(&p).is_none() || (!scanned && !online && !p.is_file()) {
                continue;
            }
            if active.insert(p.clone()) {
                paths.push(p.clone());
                changed = true;
            }
            let id = *ids.entry(p.clone()).or_insert_with(|| {
                map.push(p);
                map.len() - 1
            });
            selected.get_or_insert(id);
        }
        let items: Vec<_> = paths
            .iter()
            .map(|p| {
                let (ext, mime) = kind(p).unwrap();
                let (title, artist) = remote::names(p);
                json!({"id":ids[p],"title":title,"artist":artist,"name":p.file_stem().unwrap_or_default().to_string_lossy(),"ext":ext,"video":mime.starts_with("video"),"web":web::of(p).map(|w| w.1),"found":online::has(&covers.0, p)})
            })
            .collect();
        drop(map);
        let error = if importing && selected.is_none() {
            "No supported files found"
        } else if changed && fs::write(&saved, serde_json::to_vec(&paths).unwrap()).is_err() {
            "Could not save queue"
        } else {
            ""
        };
        let _ = view.evaluate_script(&format!("receive({},{},{:?})", json!(items), json!(selected), error));
        if let Some(id) = selected.filter(|_| play) {
            let _ = view.evaluate_script(&format!("playTrack({id})"));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn byte_ranges() {
        assert_eq!(bounds("bytes=2-5", 10), Some((2, 5)));
        assert_eq!(bounds("bytes=-3", 10), Some((7, 9)));
        assert_eq!(bounds("bytes=7-", 10), Some((7, 9)));
        assert_eq!(bounds("bytes=10-", 10), None);
        assert_eq!(bounds("bytes=0-", 1 << 30), Some((0, 2097151)));
    }
    #[test]
    fn folder_import() {
        let root = std::env::temp_dir().join(format!("rusty-scan-{}", std::process::id()));
        let album = root.join("album");
        std::fs::create_dir_all(&album).unwrap();
        let first = root.join("01.wav");
        let second = album.join("02.MP3");
        let skip = album.join("readme.txt");
        for path in [&first, &second, &skip] {
            std::fs::write(path, []).unwrap();
        }
        assert_eq!(scan_folder(root.clone()), vec![first.clone(), second.clone()]);
        for path in [first, second, skip] {
            std::fs::remove_file(path).unwrap();
        }
        std::fs::remove_dir(album).unwrap();
        std::fs::remove_dir(root).unwrap();
    }
    #[test]
    fn extensions() {
        assert!(kind(Path::new("a.Mp3")).is_some());
        assert!(kind(Path::new("a.mp3.exe")).is_none());
    }
}
