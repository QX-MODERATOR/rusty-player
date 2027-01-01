//! Drawing on what Windows itself puts together on the screen. A window is a few layers; each is painted only
//! when it changes, by the processor, and moved without being painted again. All numbers are pixels of a
//! screen of usual density. Most of this is (c) 2026 Smooth contributors, under the MIT licence in LICENSE-MIT.
use crate::color::Color;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::{
    core::*,
    Foundation::{Size, TimeSpan},
    Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat},
    Win32::{
        Foundation::{HMODULE, POINT, RECT},
        Graphics::{
            Direct2D::{Common::*, *},
            Direct3D::*,
            Direct3D11::*,
            DirectWrite::*,
            Dxgi::{Common::*, *},
            Imaging::*,
        },
        System::{
            Com::{CoCreateInstance, CLSCTX_INPROC_SERVER},
            WinRT::Composition::*,
        },
    },
    UI::Composition::*,
};
use windows_numerics::{Matrix3x2, Vector2, Vector3};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn cx(&self) -> f32 {
        self.x + self.w / 2.0
    }
    pub fn cy(&self) -> f32 {
        self.y + self.h / 2.0
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, (self.w - 2.0 * dx).max(0.0), (self.h - 2.0 * dy).max(0.0))
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        rect(self.x + dx, self.y + dy, self.w, self.h)
    }
    /// What holds both.
    pub fn around(&self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    pub fn center(&self, w: f32, h: f32) -> Rect {
        rect(self.cx() - w / 2.0, self.cy() - h / 2.0, w, h)
    }
}

/// The icons, drawn on a square of 24.
pub fn icon(name: &str) -> &'static str {
    match name {
        "tile-up" => "M6 14.500l6-6 6 6",
        "heart" => "M12 20.500C5 15.500 3 12 3 8.800C3 6 5 4 7.500 4C9.500 4 11 5 12 6.800C13 5 14.500 4 16.500 4C19 4 21 6 21 8.800C21 12 19 15.500 12 20.500Z",
        "playlist" => "M3 6h14M3 12h9M3 18h7M18 11v8M14 15h8",
        "move" => "M12 3v18M3 12h18M9.500 5.500 12 3l2.500 2.500M9.500 18.500 12 21l2.500-2.500M5.500 9.500 3 12l2.500 2.500M18.500 9.500 21 12l-2.500 2.500",
        "plus" => "M12 5v14M5 12h14",
        "chart" => "M5 20v-6M12 20V5M19 20V10",
        "mic" => "M12 3q3 0 3 3v5q0 3-3 3q-3 0-3-3V6q0-3 3-3ZM6 11q0 6 6 6q6 0 6-6M12 17v4M9 21h6",
        "share" => "M12 15V4M8 8l4-4 4 4M6 12v6q0 2 2 2h8q2 0 2-2v-6",
        "headphones" => "M4 16v-4q0-8 8-8q8 0 8 8v4M4 14h3v6H6q-2 0-2-2ZM20 14h-3v6h1q2 0 2-2Z",
        "speaker" => "M8 3h8q2 0 2 2v14q0 2-2 2H8q-2 0-2-2V5q0-2 2-2ZM12 7h.01M15 14.500a3 3 0 1 1-6 0 3 3 0 1 1 6 0",
        "screen" => "M5 4h14q2 0 2 2v8q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM8 20h8M12 16v4",
        "phone" => "M8 3h8q2 0 2 2v14q0 2-2 2H8q-2 0-2-2V5q0-2 2-2ZM11 18h2",
        "searchIcon" => "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0Zm-2 5 6 6",
        "remove" => "M6 6l12 12M18 6 6 18",
        "tick" => "m5 12.500 4.500 4.500L19 7.500",
        "ear" => "M4 10v4M8 7v10M12 4v16M16 8v8M20 10v4",
        "playNext" => "M4 5l9 6-9 6ZM17 4v10m-4-1 4 4 4-4M4 21h16",
        "toTop" => "M5 4h14M12 20V9m-5 5 5-5 5 5",
        "toEnd" => "M5 20h14M12 4v11m-5-5 5 5 5-5",
        "openWith" => "M14 4h6v6m0-6-9 9M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4",
        "copy" => "M9 9h9a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-7a2 2 0 0 1-2-2ZM5 15a2 2 0 0 1-1-2V6a2 2 0 0 1 2-2h7a2 2 0 0 1 2 1",
        "path" => "M10 14a4 4 0 0 0 6 0l3-3a4 4 0 0 0-6-6l-1 1m2 4a4 4 0 0 0-6 0l-3 3a4 4 0 0 0 6 6l1-1",
        "person" => "M16 8a4 4 0 1 1-8 0 4 4 0 1 1 8 0M4 20q1-6 8-6t8 6",
        "web" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M3 12h18M12 3q-8 9 0 18 8-9 0-18",
        "image" => "M4 5h16v14H4ZM4 16l5-5 4 4 3-3 4 4M15 9h.01",
        "info" => "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 11v5m0-8h.01",
        "rename" => "M4 20l1-4L16 5l3 3L8 19ZM13 8l3 3",
        "trash" => "M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5m4-5v5",
        "help" => "M9 8a3 3 0 1 1 5 2c-1 1-2 1-2 4M12 18h.01M22 12a10 10 0 1 1-20 0 10 10 0 1 1 20 0",
        "up" => "m6 15 6-6 6 6",
        "down" => "m6 9 6 6 6-6",
        "folder" => "M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2ZM3 10h18",
        "openTop" => "M12 4v16M4 12h16",
        "edit" => "M3 7h5m4 0h9M3 17h10m4 0h4M8 7a2 2 0 1 0 4 0 2 2 0 1 0-4 0m5 10a2 2 0 1 0 4 0 2 2 0 1 0-4 0",
        "theme" => "M12 2a10 10 0 1 0 10 10A10 10 0 0 1 12 2Z",
        "motion" => "M3 12h4l3-9 4 18 3-9h4",
        "queue" => "M3 5h18M3 12h10M3 19h10M17 10l5 4-5 4Z",
        "play" => "M7 4l13 8-13 8Z",
        "pause" => "M6 5h4v14H6zM14 5h4v14h-4z",
        "next" => "M4 5l11 7-11 7ZM19 5v14",
        "prev" => "M20 5L9 12l11 7ZM5 5v14",
        "shuffle" => "M3 6h3c5 0 7 12 12 12h3m-3-3 3 3-3 3M3 18h3q2 0 4-3m4-6q2-3 4-3h3m-3-3 3 3-3 3",
        "repeat" => "M3 11V9q0-4 4-4h13l-3-3m3 3-3 3m4 5v2q0 4-4 4H4l3-3m-3 3 3 3",
        "mute" => "M3 9h4l5-4v14l-5-4H3zM16 8q4 4 0 8m3-11q7 7 0 14",
        "silent" => "M3 9h4l5-4v14l-5-4H3zM16 9l6 6m0-6-6 6",
        "full" => "M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5",
        "music" => "M9 17V5l12-3v14M9 17a3 3 0 1 1-3-3h3M21 16a3 3 0 1 1-3-3h3",
        "tile-blend" => "M15 12a5.5 5.5 0 1 1-11 0 5.5 5.5 0 1 1 11 0M20 12a5.5 5.5 0 1 1-11 0 5.5 5.5 0 1 1 11 0",
        "tile-loud" => "M5 10v4M9 6v12M13 9v6M17 4v16M21 10v4",
        "tile-moon" => "M20 14.5A8.5 8.5 0 1 1 9.5 4a7 7 0 0 0 10.5 10.5Z",
        "tile-sun" => "M16 12a4 4 0 1 1-8 0 4 4 0 1 1 8 0M12 2v2m0 16v2M2 12h2m16 0h2M5 5l1.400 1.400m11.200 11.200L19 19M5 19l1.400-1.400M17.600 6.400 19 5",
        "tile-brush" => "M20 4 10 14m-1 0a4 4 0 0 1 2 2c0 3-3 4-7 4 2-1 1-6 5-6Z",
        "tile-drop" => "M12 3q7 8 7 12a7 7 0 0 1-14 0q0-4 7-12Z",
        "tile-words" => "M4 5h16v11h-8l-4 4v-4H4ZM8 9h8M8 12h5",
        "tile-letters" => "M3 19 8 6l5 13M5 15h6M15 19l3-8 3 8M16 17h4",
        "tile-grid" => "M4 4h6v6H4ZM14 4h6v6h-6ZM4 14h6v6H4ZM14 14h6v6h-6Z",
        "tile-keys" => "M3 6h18v12H3ZM7 10h.01M11 10h.01M15 10h.01M8 14h8",
        "tile-record" => "M12 3.5a8.5 8.5 0 1 0 0 17a8.5 8.5 0 0 0 0-17ZM12 9.5a2.5 2.5 0 1 0 0 5a2.5 2.5 0 0 0 0-5Z",
        "tile-layers" => "M12 3l9 5-9 5-9-5ZM3 13l9 5 9-5",
        "tile-cube" => "M12 3l8 4.500v9L12 21l-8-4.500v-9ZM4 7.500l8 4.500 8-4.500M12 12v9",
        "tile-hand" => "M5 3l14 7-6 2-2 6Z",
        "tile-mates" => "M12 8a3 3 0 1 1-6 0 3 3 0 1 1 6 0M3 19q0-6 6-6q6 0 6 6M15 5.200a3 3 0 0 1 0 5.600M17.500 13.600q3.500 1 3.500 5.400",
        "tile-star" => "M12 3l2.500 6.500L21 12l-6.500 2.500L12 21l-2.500-6.500L3 12l6.500-2.500Z",
        "offline" => "M12 3a9 9 0 1 0 0 18a9 9 0 0 0 0-18ZM12 7.500v8.500M8 12.500l4 4 4-4",
        "tile-battery" => "M3 8h15v9H3ZM21 11v3M6 11v3M9 11v3",
        "tile-scribe" => "M12 3l1.800 5.200L19 10l-5.200 1.800L12 17l-1.800-5.200L5 10l5.200-1.800ZM18 16v4M16 18h4",
        "tile-screen" => "M3 5h18v11H3ZM9 20h6M12 16v4",
        "tile-lock" => "M6 11h12v9H6ZM8.500 11V8a3.500 3.500 0 0 1 7 0v3",
        "tile-pin" => "M9 3h6l-1 6 3 4H7l3-4ZM12 13v8",
        "tile-stays" => "M4 5h16v11H4ZM9 20h6M10.500 8v5l4-2.500Z",
        "tile-bell" => "M6 16v-5a6 6 0 0 1 12 0v5l2 2H4ZM10 21h4",
        "tile-update" => "M12 4v11M7 11l5 5 5-5M5 20h14",
        "tile-back" => "m15 5-7 7 7 7",
        "tile-go" => "m9 5 7 7-7 7",
        "tile-choose" => "m7 9 5-5 5 5M7 15l5 5 5-5",
        "minimize" => "M5 15h14",
        "maximize" => "M7 7h10v10H7Z",
        "restore" => "M9 9V6h9v9h-3M6 9h9v9H6Z",
        _ => "M6 6l12 12M18 6 6 18",
    }
}

/// The sign of a word, if it says in which direction it is written.
pub fn leftwards(s: &str) -> bool {
    s.chars().find(|c| c.is_alphabetic()).is_some_and(|c| matches!(c as u32, 0x590..=0x8ff | 0xfb1d..=0xfdff | 0xfe70..=0xfeff))
}
/// The numbers and letters of a path of SVG.
enum Bit {
    Do(char),
    Is(f32),
}
fn bits(path: &str) -> Vec<Bit> {
    let (mut out, mut n) = (vec![], String::new());
    let end = |n: &mut String, out: &mut Vec<Bit>| {
        if let Ok(v) = n.parse() {
            out.push(Bit::Is(v));
        }
        n.clear();
    };
    for c in path.chars() {
        match c {
            '0'..='9' => n.push(c),
            '.' if !n.contains('.') => n.push(c),
            '.' | '-' => {
                end(&mut n, &mut out);
                n.push(c);
            }
            _ => {
                end(&mut n, &mut out);
                if c.is_ascii_alphabetic() {
                    out.push(Bit::Do(c));
                }
            }
        }
    }
    end(&mut n, &mut out);
    out
}
fn trace(path: &str, s: &ID2D1GeometrySink) {
    let bits = bits(path);
    let (mut i, mut now, mut begin, mut open) = (0, (0.0, 0.0), (0.0, 0.0), false);
    let mut what = 'M';
    let lift = |open: &mut bool, end| {
        if std::mem::take(open) {
            unsafe { s.EndFigure(end) }
        }
    };
    while i < bits.len() {
        if let Bit::Do(c) = bits[i] {
            what = c;
            i += 1;
        }
        let mut next = || match bits.get(i) {
            Some(Bit::Is(v)) => {
                i += 1;
                *v
            }
            _ => 0.0,
        };
        let from = if what.is_ascii_lowercase() { now } else { (0.0, 0.0) };
        match what.to_ascii_lowercase() {
            'z' => {
                lift(&mut open, D2D1_FIGURE_END_CLOSED);
                now = begin;
                continue;
            }
            'm' => {
                lift(&mut open, D2D1_FIGURE_END_OPEN);
                now = (from.0 + next(), from.1 + next());
                begin = now;
                // More numbers after these are lines.
                what = if what == 'm' { 'l' } else { 'L' };
                continue;
            }
            _ => (),
        }
        unsafe {
            if !open {
                s.BeginFigure(v2(now.0, now.1), D2D1_FIGURE_BEGIN_FILLED);
                open = true;
            }
            match what.to_ascii_lowercase() {
                'l' => now = (from.0 + next(), from.1 + next()),
                'h' => now.0 = from.0 + next(),
                'v' => now.1 = from.1 + next(),
                'q' => {
                    let mid = v2(from.0 + next(), from.1 + next());
                    now = (from.0 + next(), from.1 + next());
                    s.AddQuadraticBezier(&D2D1_QUADRATIC_BEZIER_SEGMENT { point1: mid, point2: v2(now.0, now.1) });
                    continue;
                }
                'c' => {
                    let (a, b) = (v2(from.0 + next(), from.1 + next()), v2(from.0 + next(), from.1 + next()));
                    now = (from.0 + next(), from.1 + next());
                    s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: a, point2: b, point3: v2(now.0, now.1) });
                    continue;
                }
                'a' => {
                    let (w, h, turn, large, sweep) = (next(), next(), next(), next(), next());
                    now = (from.0 + next(), from.1 + next());
                    s.AddArc(&D2D1_ARC_SEGMENT {
                        point: v2(now.0, now.1),
                        size: D2D_SIZE_F { width: w, height: h },
                        rotationAngle: turn,
                        sweepDirection: if sweep > 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                        arcSize: if large > 0.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    });
                    continue;
                }
                // Not a letter it knows: end rather than turn in circles.
                _ => break,
            }
            s.AddLine(v2(now.0, now.1));
        }
    }
    lift(&mut open, D2D1_FIGURE_END_OPEN);
}
/// A picture file as pixels, cut to a square of `side`. For any thread that knows COM.
pub fn decode(bytes: &[u8], side: u32) -> Result<Vec<u8>> {
    decode_to(bytes, side, side)
}
/// The same, cut to any other form.
pub fn decode_to(bytes: &[u8], wide: u32, high: u32) -> Result<Vec<u8>> {
    unsafe {
        let all: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = all.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let first = all.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        first.GetSize(&mut w, &mut h)?;
        let k = (wide as f64 / w.max(1) as f64).max(high as f64 / h.max(1) as f64);
        let (sw, sh) = (((w as f64 * k) as u32).max(wide), ((h as f64 * k) as u32).max(high));
        let scaler = all.CreateBitmapScaler()?;
        scaler.Initialize(&first, sw, sh, WICBitmapInterpolationModeFant)?;
        let to = all.CreateFormatConverter()?;
        to.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut out = vec![0; (wide * high * 4) as usize];
        let part = WICRect { X: ((sw - wide) / 2) as i32, Y: ((sh - high) / 2) as i32, Width: wide as i32, Height: high as i32 };
        to.CopyPixels(&part, wide * 4, &mut out)?;
        Ok(out)
    }
}

/// Such pixels as a picture that is quick to send.
pub fn jpeg(pixels: &[u8], (w, h): (u32, u32)) -> Result<Vec<u8>> {
    unsafe {
        let all: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let picture = all.CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, pixels)?;
        let out = windows::Win32::UI::Shell::SHCreateMemStream(None).ok_or_else(Error::empty)?;
        let coder = all.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        coder.Initialize(&out, WICBitmapEncoderNoCache)?;
        let mut page = None;
        coder.CreateNewFrame(&mut page, std::ptr::null_mut())?;
        let page = page.ok_or_else(Error::empty)?;
        page.Initialize(None)?;
        page.SetSize(w, h)?;
        let mut kind = GUID_WICPixelFormat24bppBGR;
        page.SetPixelFormat(&mut kind)?;
        let to = all.CreateFormatConverter()?;
        to.Initialize(&picture, &kind, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        page.WriteSource(&to, std::ptr::null())?;
        page.Commit()?;
        coder.Commit()?;
        let mut long = 0;
        out.Seek(0, windows::Win32::System::Com::STREAM_SEEK_END, Some(&mut long))?;
        out.Seek(0, windows::Win32::System::Com::STREAM_SEEK_SET, None)?;
        let (mut bytes, mut got) = (vec![0u8; long as usize], 0);
        out.Read(bytes.as_mut_ptr() as _, long as u32, Some(&mut got)).ok()?;
        bytes.truncate(got as usize);
        Ok(bytes)
    }
}

pub struct Gfx {
    pub compositor: Compositor,
    pub factory: ID2D1Factory1,
    device: RefCell<ID2D1Device>,
    d3d: RefCell<ID3D11Device>,
    surfaces: CompositionGraphicsDevice,
    pub shared: Rc<Shared>,
    /// Bumped when the graphics device is replaced; every surface must be painted again.
    generation: Cell<u64>,
    icons: RefCell<HashMap<String, ID2D1PathGeometry1>>,
    /// Old pictures that fade away over the new ones.
    ghosts: RefCell<Vec<(SpriteVisual, SpriteVisual, Instant)>>,
}

/// Painting happens on the processor: a page is a few milliseconds of work, once, and every
/// movement after that belongs to the system compositor. A device on the graphics card paints no
/// faster and costs some 80 MB of driver memory, a dozen threads, and on laptops an awake card.
fn d3d_device() -> Result<ID3D11Device> {
    unsafe {
        let mut dev = None;
        let mut last = Error::empty();
        for kind in [D3D_DRIVER_TYPE_WARP, D3D_DRIVER_TYPE_HARDWARE] {
            match D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut dev), None, None) {
                Ok(()) => break,
                Err(e) => last = e,
            }
        }
        dev.ok_or(last)
    }
}

impl Gfx {
    /// `compositor` belongs to the window.
    pub fn new(compositor: Compositor) -> Result<Rc<Gfx>> {
        unsafe {
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d3d = d3d_device()?;
            let device = factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
            let surfaces = compositor.cast::<ICompositorInterop>()?.CreateGraphicsDevice(&device)?;
            Ok(Rc::new(Gfx {
                compositor,
                shared: Rc::new(Shared::new(&factory)?),
                factory,
                device: RefCell::new(device),
                d3d: RefCell::new(d3d),
                surfaces,
                generation: Cell::new(1),
                icons: RefCell::default(),
                ghosts: RefCell::default(),
            }))
        }
    }
    pub fn generation(&self) -> u64 {
        self.generation.get()
    }
    /// Call when the display changes or painting fails. Returns true when everything must be repainted.
    pub fn recover(&self) -> bool {
        unsafe {
            if self.d3d.borrow().GetDeviceRemovedReason().is_ok() {
                return false;
            }
            let made = (|| -> Result<()> {
                let d3d = d3d_device()?;
                let device = self.factory.CreateDevice(&d3d.cast::<IDXGIDevice>()?)?;
                self.surfaces.cast::<ICompositionGraphicsDeviceInterop>()?.SetRenderingDevice(&device)?;
                *self.d3d.borrow_mut() = d3d;
                *self.device.borrow_mut() = device;
                Ok(())
            })();
            if made.is_ok() {
                self.generation.set(self.generation.get() + 1);
            }
            made.is_ok()
        }
    }
    pub fn layer(self: &Rc<Self>) -> Result<Layer> {
        Ok(Layer {
            visual: self.compositor.CreateSpriteVisual()?,
            brush: self.compositor.CreateSurfaceBrush()?,
            gfx: self.clone(),
            surface: RefCell::new(None),
            size: Cell::new((0, 0)),
            painted: Cell::new(0),
            placed: Cell::new(Vector3::default()),
        })
    }
    /// Nothing is painted for a while: the driver may have its memory back.
    pub fn trim(&self) {
        if let Ok(d) = self.d3d.borrow().cast::<IDXGIDevice3>() {
            unsafe { d.Trim() }
        }
    }
    /// What is painted for a file or for others, as BGRA.
    pub fn picture(&self, w: u32, h: u32, draw: impl FnOnce(&mut Painter)) -> Result<Vec<u8>> {
        unsafe {
            let dc = self.device.borrow().CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let of = |options| D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: options,
                ..Default::default()
            };
            let size = D2D_SIZE_U { width: w, height: h };
            let on = dc.CreateBitmap(size, None, 0, &of(D2D1_BITMAP_OPTIONS_TARGET))?;
            dc.SetTarget(&on);
            dc.BeginDraw();
            dc.Clear(None);
            draw(&mut Painter::new(&dc, self, Matrix3x2::identity(), 1.0, rect(0.0, 0.0, w as f32, h as f32)));
            dc.EndDraw(None, None)?;
            let seen = dc.CreateBitmap(size, None, 0, &of(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW))?;
            seen.CopyFromBitmap(None, &on, None)?;
            let m = seen.Map(D2D1_MAP_OPTIONS_READ)?;
            let all = (0..h).flat_map(|y| std::slice::from_raw_parts(m.bits.add((y * m.pitch) as usize), w as usize * 4).iter().copied()).collect();
            seen.Unmap()?;
            Ok(all)
        }
    }
    /// Let go what has faded away. Says when the next one will have.
    pub fn sweep(&self) -> Option<Instant> {
        let mut all = self.ghosts.borrow_mut();
        all.retain(|(under, ghost, end)| {
            let still = *end > Instant::now();
            if !still {
                let _ = under.Children().and_then(|c| c.Remove(ghost));
            }
            still
        });
        all.iter().map(|g| g.2).min()
    }
}

/// A piece of painted content: one visual, one surface.
pub struct Layer {
    pub visual: SpriteVisual,
    brush: CompositionSurfaceBrush,
    gfx: Rc<Gfx>,
    surface: RefCell<Option<CompositionDrawingSurface>>,
    size: Cell<(i32, i32)>,
    painted: Cell<u64>,
    placed: Cell<Vector3>,
}

impl Layer {
    /// A soft shadow of what is painted on it, or a light, if it is of a bright colour.
    pub fn shadow(&self, blur: f32, col: Color, below: f32) -> Result<()> {
        let s = self.gfx.compositor.CreateDropShadow()?;
        let v = |c: f32| (c * 255.0).round() as u8;
        s.SetColor(windows::UI::Color { A: v(col.a), R: v(col.r), G: v(col.g), B: v(col.b) })?;
        s.SetBlurRadius(blur)?;
        s.SetOffset(Vector3 { X: 0.0, Y: below, Z: 0.0 })?;
        s.SetMask(&self.brush)?;
        self.visual.SetShadow(&s)
    }
    /// Where it belongs. A movement towards it goes on.
    pub fn place(&self, to: Vector3) -> Result<()> {
        if self.placed.replace(to) == to {
            return Ok(());
        }
        self.visual.SetOffset(to)
    }
    pub fn placed(&self) -> Vector3 {
        self.placed.get()
    }
    /// What is on it now fades away over what is painted next. Only for what nothing shines through.
    pub fn melt(&self, ms: u64) -> Result<()> {
        let Some(old) = self.surface.borrow_mut().take() else { return Ok(()) };
        let c = &self.gfx.compositor;
        let (ghost, brush) = (c.CreateSpriteVisual()?, c.CreateSurfaceBrushWithSurface(&old)?);
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        ghost.SetBrush(&brush)?;
        ghost.SetSize(self.visual.Size()?)?;
        self.visual.Children()?.InsertAtTop(&ghost)?;
        let a = c.CreateScalarKeyFrameAnimation()?;
        a.InsertKeyFrame(0.0, 1.0)?;
        a.InsertKeyFrame(1.0, 0.0)?;
        a.SetDuration(TimeSpan { Duration: ms as i64 * 10_000 })?;
        ghost.cast::<CompositionObject>()?.StartAnimation(h!("Opacity"), &a)?;
        self.gfx.ghosts.borrow_mut().push((self.visual.clone(), ghost, Instant::now() + Duration::from_millis(ms + 30)));
        Ok(())
    }
    /// Paint `w`×`h` DIPs at `scale`. The surface is reused while the size stays the same.
    pub fn paint(&self, w: f32, h: f32, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        self.paint_part(rect(0.0, 0.0, w, h), scale, draw)
    }
    /// Paint the part `a` of something larger, in its places.
    pub fn paint_part(&self, a: Rect, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        self.paint_only(a, None, scale, draw)
    }
    /// A brush with the part of it that begins there, in pixels.
    pub fn cut(&self, x: f32, y: f32) -> Result<CompositionSurfaceBrush> {
        let b = self.gfx.compositor.CreateSurfaceBrush()?;
        if let Some(s) = self.surface.borrow().as_ref() {
            b.SetSurface(s)?;
        }
        b.SetStretch(CompositionStretch::None)?;
        b.SetHorizontalAlignmentRatio(0.0)?;
        b.SetVerticalAlignmentRatio(0.0)?;
        b.SetOffset(Vector2 { X: -x, Y: -y })?;
        Ok(b)
    }
    /// Whether what was painted is still there.
    pub fn lasts(&self) -> bool {
        self.surface.borrow().is_some() && self.painted.get() == self.gfx.generation()
    }
    /// Only `some` of it is painted again; the rest stays as it was.
    pub fn paint_only(&self, a: Rect, some: Option<Rect>, scale: f32, draw: impl FnOnce(&mut Painter)) -> Result<()> {
        let (w, h) = (a.w, a.h);
        let px = ((w * scale).ceil().max(1.0) as i32, (h * scale).ceil().max(1.0) as i32);
        unsafe {
            let mut slot = self.surface.borrow_mut();
            if slot.is_none() {
                let s = self.gfx.surfaces.CreateDrawingSurface(Size { Width: px.0 as f32, Height: px.1 as f32 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
                self.brush.SetSurface(&s)?;
                self.brush.SetStretch(CompositionStretch::None)?;
                self.brush.SetHorizontalAlignmentRatio(0.0)?;
                self.brush.SetVerticalAlignmentRatio(0.0)?;
                self.visual.SetBrush(&self.brush)?;
                *slot = Some(s);
                self.size.set(px);
            }
            let interop: ICompositionDrawingSurfaceInterop = slot.as_ref().unwrap().cast()?;
            if self.size.get() != px {
                interop.Resize(windows::Win32::Foundation::SIZE { cx: px.0, cy: px.1 })?;
                self.size.set(px);
            }
            self.visual.SetSize(Vector2 { X: px.0 as f32, Y: px.1 as f32 })?;
            let mut at = POINT::default();
            let part = some.map(|s| RECT {
                left: (((s.x - a.x) * scale).floor() as i32).clamp(0, px.0 - 1),
                top: (((s.y - a.y) * scale).floor() as i32).clamp(0, px.1 - 1),
                right: (((s.right() - a.x) * scale).ceil() as i32).clamp(1, px.0),
                bottom: (((s.bottom() - a.y) * scale).ceil() as i32).clamp(1, px.1),
            });
            let dc: ID2D1DeviceContext = interop.BeginDraw(part.as_ref().map(|p| p as *const _), &mut at)?;
            if let Some(p) = &part {
                (at.x, at.y) = (at.x - p.left, at.y - p.top);
            }
            dc.SetDpi(96.0, 96.0);
            let base = Matrix3x2 { M11: scale, M12: 0.0, M21: 0.0, M22: scale, M31: at.x as f32 - (a.x * scale).round(), M32: at.y as f32 - (a.y * scale).round() };
            dc.SetTransform(&base);
            if let Some(p) = &part {
                let s = 1.0 / scale;
                let edge = D2D_RECT_F { left: a.x + p.left as f32 * s, top: a.y + p.top as f32 * s, right: a.x + p.right as f32 * s, bottom: a.y + p.bottom as f32 * s };
                dc.PushAxisAlignedClip(&edge, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            dc.Clear(None);
            draw(&mut Painter::new(&dc, &self.gfx, base, scale, some.unwrap_or(a)));
            if part.is_some() {
                dc.PopAxisAlignedClip();
            }
            interop.EndDraw()?;
            self.painted.set(self.gfx.generation());
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub size: f32,
    pub weight: u16,
    pub align: Align,
    pub color: Color,
    /// Break into lines instead of ending with an ellipsis.
    pub wrap: bool,
}

/// A weight that means letters of one width.
pub const MONO: u16 = 1;
type Key = (u32, u16, Align, bool);

/// Fonts; the same for every device.
pub struct Shared {
    dwrite: IDWriteFactory,
    formats: RefCell<HashMap<Key, IDWriteTextFormat>>,
    /// For small letters, for large ones, and for those of one width.
    family: [HSTRING; 3],
    round: ID2D1StrokeStyle,
    /// Figures of equal width, so clocks and percentages do not wobble.
    tabular: IDWriteTypography,
    widths: RefCell<Widths>,
}

/// The size of a line of text, by its text, size and weight.
type Widths = HashMap<(String, u32, u16), (f32, f32)>;

impl Shared {
    pub(crate) fn new(factory: &ID2D1Factory1) -> Result<Self> {
        unsafe {
            let cap = D2D1_STROKE_STYLE_PROPERTIES { startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 1.0, ..Default::default() };
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let tabular = dwrite.CreateTypography()?;
            tabular.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, parameter: 1 })?;
            // Windows 10 has the older ones.
            let mut all = None;
            dwrite.GetSystemFontCollection(&mut all, false)?;
            let there = |name: &str| {
                let (mut i, mut found) = (0, BOOL(0));
                let old = cfg!(debug_assertions) && std::env::var_os("RUSTY_TEN").is_some();
                !old && all.as_ref().is_some_and(|a| a.FindFamilyName(&HSTRING::from(name), &mut i, &mut found).is_ok() && found.as_bool())
            };
            let family =
                [("Segoe UI Variable Text", "Segoe UI"), ("Segoe UI Variable Display", "Segoe UI"), ("Cascadia Mono", "Consolas")].map(|(new, old)| HSTRING::from(if there(new) { new } else { old }));
            Ok(Self { dwrite, tabular, widths: Default::default(), formats: Default::default(), family, round: factory.cast::<ID2D1Factory>()?.CreateStrokeStyle(&cap, None)? })
        }
    }
    fn format(&self, size: f32, weight: u16, align: Align, wrap: bool) -> Result<IDWriteTextFormat> {
        let key = ((size * 100.0) as u32, weight, align, wrap);
        if let Some(f) = self.formats.borrow().get(&key) {
            return Ok(f.clone());
        }
        unsafe {
            let name = &self.family[if weight == MONO { 2 } else { (size >= 18.0) as usize }];
            let f =
                self.dwrite.CreateTextFormat(name, None, DWRITE_FONT_WEIGHT(if weight == MONO { 400 } else { weight as i32 }), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!(""))?;
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER })?;
            f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
            let dots = self.dwrite.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &dots)?;
            self.formats.borrow_mut().insert(key, f.clone());
            Ok(f)
        }
    }
    fn layout(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> Result<IDWriteTextLayout> {
        unsafe {
            let f = self.format(size, weight, Align::Left, wrap.is_some())?;
            let l = self.dwrite.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, wrap.unwrap_or(1e5), 1e5)?;
            l.SetTypography(&self.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            Ok(l)
        }
    }
    /// Width and height of one line, or of a wrapped paragraph.
    pub fn measure(&self, text: &str, size: f32, weight: u16, wrap: Option<f32>) -> (f32, f32) {
        let key = (text.to_string(), (size * 100.0) as u32, weight);
        if let Some(m) = self.widths.borrow().get(&key).filter(|_| wrap.is_none()) {
            return *m;
        }
        let mut m = DWRITE_TEXT_METRICS::default();
        let Ok(()) = self.layout(text, size, weight, wrap).and_then(|l| unsafe { l.GetMetrics(&mut m) }) else { return (0.0, 0.0) };
        let out = (m.widthIncludingTrailingWhitespace, m.height);
        if wrap.is_none() {
            let mut w = self.widths.borrow_mut();
            if w.len() > 2000 {
                w.clear();
            }
            w.insert(key, out);
        }
        out
    }
}

/// An image in main memory; uploaded once per device.
pub struct Bitmap {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA.
    pub bgra: Vec<u8>,
    gpu: RefCell<Option<(u64, ID2D1Bitmap1)>>,
}

impl Bitmap {
    pub fn new(w: u32, h: u32, bgra: Vec<u8>) -> Rc<Bitmap> {
        assert_eq!(bgra.len(), (w * h * 4) as usize);
        Rc::new(Bitmap { w, h, bgra, gpu: RefCell::new(None) })
    }
}

pub struct Painter<'a> {
    dc: &'a ID2D1DeviceContext,
    gfx: &'a Gfx,
    base: Matrix3x2,
    pub scale: f32,
    /// What can be seen of the area; anything outside is not worth drawing.
    seen: Rect,
    clips: Vec<Rect>,
}

fn c(v: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: v.r, g: v.g, b: v.b, a: v.a }
}
fn r(v: Rect) -> D2D_RECT_F {
    D2D_RECT_F { left: v.x, top: v.y, right: v.right(), bottom: v.bottom() }
}
fn v2(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

impl<'a> Painter<'a> {
    pub(crate) fn new(dc: &'a ID2D1DeviceContext, gfx: &'a Gfx, base: Matrix3x2, scale: f32, seen: Rect) -> Self {
        unsafe {
            dc.SetTransform(&base);
            dc.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        }
        Self { dc, gfx, base, scale, seen, clips: vec![] }
    }
    /// Whether any of `a` shows.
    pub fn sees(&self, a: Rect) -> bool {
        a.x < self.seen.right() && a.right() > self.seen.x && a.y < self.seen.bottom() && a.bottom() > self.seen.y
    }
    fn brush(&self, col: Color) -> Option<ID2D1SolidColorBrush> {
        unsafe { self.dc.CreateSolidColorBrush(&c(col), None).ok() }
    }
    fn gradient(&self, stops: &[(f32, Color)], a: (f32, f32), b: (f32, f32)) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let col = self.dc.cast::<ID2D1RenderTarget>().ok()?.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            self.dc.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v2(a.0, a.1), endPoint: v2(b.0, b.1) }, None, &col).ok()
        }
    }
    pub fn fill(&self, a: Rect, radius: f32, col: Color) {
        if col.a <= 0.0 || a.w <= 0.0 || a.h <= 0.0 || !self.sees(a) {
            return;
        }
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn fill_gradient(&self, a: Rect, radius: f32, stops: &[(f32, Color)], horizontal: bool) {
        let q = radius.min(a.w / 2.0).min(a.h / 2.0);
        let end = if horizontal { (a.right(), a.y) } else { (a.x, a.bottom()) };
        if let Some(b) = self.gradient(stops, (a.x, a.y), end) {
            unsafe { self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b) }
        }
    }
    pub fn stroke(&self, a: Rect, radius: f32, width: f32, col: Color) {
        let a = a.inset(width / 2.0, width / 2.0);
        let q = (radius - width / 2.0).max(0.0).min(a.w / 2.0).min(a.h / 2.0);
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: q, radiusY: q }, &b, width, None) }
        }
    }
    pub fn circle(&self, x: f32, y: f32, radius: f32, col: Color) {
        if let Some(b) = self.brush(col) {
            unsafe { self.dc.FillEllipse(&D2D1_ELLIPSE { point: v2(x, y), radiusX: radius, radiusY: radius }, &b) }
        }
    }
    /// A part of a circle with round ends, clockwise from the top; angles in turns.
    pub fn arc(&self, x: f32, y: f32, radius: f32, part: f32, width: f32, col: Color) {
        let end = part.clamp(0.0, 0.9999) * std::f32::consts::TAU;
        let shape = self.path(|s| unsafe {
            s.BeginFigure(v2(x, y - radius), D2D1_FIGURE_BEGIN_HOLLOW);
            s.AddArc(&D2D1_ARC_SEGMENT {
                point: v2(x + radius * end.sin(), y - radius * end.cos()),
                size: D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if part > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            s.EndFigure(D2D1_FIGURE_END_OPEN);
        });
        if let (Some(g), Some(b)) = (shape, self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, &self.gfx.shared.round) }
        }
    }
    /// Any shape, filled. It is drawn in the units it was made in.
    pub fn shape(&self, d: &str, col: Color) {
        if let (Some(g), Some(b)) = (self.path(|s| trace(d, s)), self.brush(col)) {
            unsafe { self.dc.FillGeometry(&g, &b, None) }
        }
    }
    /// A line through all of these places, and what is between it and a height.
    pub fn curve(&self, all: &[(f32, f32)], under: Option<(f32, Color)>, width: f32, col: Color) {
        let [first, rest @ ..] = all else { return };
        let trace = |s: &ID2D1GeometrySink, close: Option<f32>| unsafe {
            s.BeginFigure(v2(first.0, first.1), if close.is_some() { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW });
            rest.iter().for_each(|p| s.AddLine(v2(p.0, p.1)));
            if let (Some(y), Some(last)) = (close, all.last()) {
                s.AddLine(v2(last.0, y));
                s.AddLine(v2(first.0, y));
            }
            s.EndFigure(if close.is_some() { D2D1_FIGURE_END_CLOSED } else { D2D1_FIGURE_END_OPEN });
        };
        if let Some((y, c)) = under {
            if let (Some(g), Some(b)) = (self.path(|s| trace(s, Some(y))), self.brush(c)) {
                unsafe { self.dc.FillGeometry(&g, &b, None) }
            }
        }
        if let (Some(g), Some(b)) = (self.path(|s| trace(s, None)), self.brush(col)) {
            unsafe { self.dc.DrawGeometry(&g, &b, width, None) }
        }
    }
    fn path(&self, build: impl FnOnce(&ID2D1GeometrySink)) -> Option<ID2D1PathGeometry1> {
        unsafe {
            let g = self.gfx.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            build(&s);
            s.Close().ok()?;
            Some(g)
        }
    }
    /// One line, vertically centred in `a`, ending with an ellipsis when it does not fit.
    pub fn text(&self, s: &str, a: Rect, t: TextStyle) {
        if s.is_empty() || a.w <= 0.0 || !self.sees(a) {
            return;
        }
        let Some(b) = self.brush(t.color) else { return };
        unsafe {
            let sh = &self.gfx.shared;
            let Ok(f) = sh.format(t.size, t.weight, t.align, t.wrap) else { return };
            let utf: Vec<u16> = s.encode_utf16().collect();
            let Ok(l) = sh.dwrite.CreateTextLayout(&utf, &f, a.w, a.h) else { return };
            let _ = l.SetTypography(&sh.tabular, DWRITE_TEXT_RANGE { startPosition: 0, length: utf.len() as u32 });
            if leftwards(s) {
                let _ = l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
            }
            self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP);
        }
    }
    pub fn measure(&self, s: &str, size: f32, weight: u16) -> f32 {
        self.gfx.shared.measure(s, size, weight, None).0
    }
    /// One of the icons, as big as `a`, in lines or filled as well.
    pub fn icon(&self, name: &str, a: Rect, col: Color, full: bool) {
        if !self.sees(a) {
            return;
        }
        let known = self.gfx.icons.borrow().get(name).cloned();
        let shape = known.or_else(|| {
            let made = self.path(|s| trace(icon(name), s))?;
            self.gfx.icons.borrow_mut().insert(name.into(), made.clone());
            Some(made)
        });
        if let (Some(g), Some(b)) = (shape, self.brush(col)) {
            let k = a.w / 24.0;
            unsafe {
                self.dc.SetTransform(&Matrix3x2 { M11: k * self.scale, M12: 0.0, M21: 0.0, M22: k * self.scale, M31: self.base.M31 + a.x * self.scale, M32: self.base.M32 + a.y * self.scale });
                if full {
                    self.dc.FillGeometry(&g, &b, None);
                }
                self.dc.DrawGeometry(&g, &b, 1.7, &self.gfx.shared.round);
                self.dc.SetTransform(&self.base);
            }
        }
    }
    /// Light that fades outwards from a point, in a rounded box.
    pub fn glow(&self, a: Rect, radius: f32, at: (f32, f32), wide: (f32, f32), stops: &[(f32, Color)]) {
        unsafe {
            let s: Vec<_> = stops.iter().map(|s| D2D1_GRADIENT_STOP { position: s.0, color: c(s.1) }).collect();
            let made = self.dc.cast::<ID2D1RenderTarget>().and_then(|t| t.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)).and_then(|all| {
                let how = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: v2(at.0, at.1), gradientOriginOffset: v2(0.0, 0.0), radiusX: wide.0, radiusY: wide.1 };
                self.dc.CreateRadialGradientBrush(&how, None, &all)
            });
            if let Ok(b) = made {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &b);
            }
        }
    }
    /// A line that is written: with the place where it goes on, or all of it chosen.
    pub fn field(&mut self, s: &str, a: Rect, t: TextStyle, caret: Option<usize>, chosen: Option<Color>) {
        let sh = &self.gfx.shared;
        let utf: Vec<u16> = s.encode_utf16().collect();
        let long = sh.measure(s, t.size, t.weight, None).0 + 2.0;
        let wide = long.max(a.w);
        let made = sh.format(t.size, t.weight, t.align, false).and_then(|f| unsafe { sh.dwrite.CreateTextLayout(&utf, &f, wide, a.h) });
        let (Ok(l), Some(b)) = (made, self.brush(t.color)) else { return };
        let left = leftwards(s);
        self.clip(a);
        unsafe {
            if left {
                let _ = l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
            }
            let (mut x, mut y, mut m) = (0.0, 0.0, DWRITE_HIT_TEST_METRICS::default());
            let _ = l.HitTestTextPosition(caret.unwrap_or(0) as u32, false, &mut x, &mut y, &mut m);
            let mut from = if left { a.right() - wide } else { a.x };
            if caret.is_some() {
                // The place where it goes on has to be seen.
                from += (a.x - from - x).max(0.0) + (a.right() - 2.0 - from - x).min(0.0);
            }
            if let Some(c) = chosen {
                self.fill(rect(if left { from + wide - long } else { from }, a.cy() - 11.0, long, 22.0), 3.0, c);
            }
            self.dc.DrawTextLayout(v2(from, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            if caret.is_some() && chosen.is_none() {
                self.fill(rect(from + x, a.cy() - 9.0, 1.4, 18.0), 0.0, t.color);
            }
        }
        self.unclip();
    }
    /// A line of a song from its own side, each word in its own colour. Says how high it is.
    pub fn verse(&self, words: &[(&str, Color)], a: Rect, size: f32, weight: u16, show: bool) -> f32 {
        self.verse_from(words, a, size, weight, show, Align::Left)
    }
    /// The same from the right, whichever way it is read.
    pub fn verse_at(&self, words: &[(&str, Color)], a: Rect, size: f32, weight: u16, left: bool) -> f32 {
        let own = words.iter().map(|w| w.0).collect::<Vec<_>>().join(" ");
        self.verse_from(words, a, size, weight, true, if leftwards(&own) == left { Align::Right } else { Align::Left })
    }
    /// The same in the middle.
    pub fn verse_mid(&self, words: &[(&str, Color)], a: Rect, size: f32, weight: u16, show: bool) -> f32 {
        self.verse_from(words, a, size, weight, show, Align::Center)
    }
    /// Where each word of it is. `left`: from which side, or in the middle.
    pub fn verse_boxes(&self, words: &[&str], a: Rect, size: f32, weight: u16, left: Option<bool>) -> Vec<Rect> {
        let mut at = 0;
        let ends = words.iter().map(|w| {
            let long = w.encode_utf16().count() as u32;
            at += long + 1;
            (at - long - 1, long)
        });
        self.parts_of(&words.join(" "), &ends.collect::<Vec<_>>(), a, size, weight, left)
    }
    /// Where each letter of one word of it is.
    pub fn verse_letters(&self, words: &[&str], which: usize, a: Rect, size: f32, weight: u16, left: Option<bool>) -> Vec<Rect> {
        let mut at: u32 = words[..which].iter().map(|w| w.encode_utf16().count() as u32 + 1).sum();
        let each = words[which].chars().map(|c| {
            let long = c.len_utf16() as u32;
            at += long;
            (at - long, long)
        });
        self.parts_of(&words.join(" "), &each.collect::<Vec<_>>(), a, size, weight, left)
    }
    fn parts_of(&self, text: &str, parts: &[(u32, u32)], a: Rect, size: f32, weight: u16, left: Option<bool>) -> Vec<Rect> {
        let utf: Vec<u16> = text.encode_utf16().collect();
        let sh = &self.gfx.shared;
        let align = match left {
            None => Align::Center,
            Some(left) if leftwards(text) == left => Align::Right,
            _ => Align::Left,
        };
        let Ok(l) = sh.format(size, weight, align, true).and_then(|f| unsafe { sh.dwrite.CreateTextLayout(&utf, &f, a.w, 1e4) }) else { return vec![] };
        if leftwards(text) {
            let _ = unsafe { l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT) };
        }
        let one = |(at, long): &(u32, u32)| {
            let (mut one, mut n) = ([DWRITE_HIT_TEST_METRICS::default(); 4], 0);
            let _ = unsafe { l.HitTestTextRange(*at, *long, a.x, a.y, Some(&mut one), &mut n) };
            rect(one[0].left, one[0].top, one[0].width, one[0].height)
        };
        parts.iter().map(one).collect()
    }
    fn verse_from(&self, words: &[(&str, Color)], a: Rect, size: f32, weight: u16, show: bool, align: Align) -> f32 {
        let text = words.iter().map(|w| w.0).collect::<Vec<_>>().join(" ");
        let utf: Vec<u16> = text.encode_utf16().collect();
        let sh = &self.gfx.shared;
        let made = sh.format(size, weight, align, true).and_then(|f| unsafe { sh.dwrite.CreateTextLayout(&utf, &f, a.w, 1e4) });
        let Ok(l) = made else { return 0.0 };
        unsafe {
            if leftwards(&text) {
                let _ = l.SetReadingDirection(DWRITE_READING_DIRECTION_RIGHT_TO_LEFT);
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            let _ = l.GetMetrics(&mut m);
            if show && self.sees(rect(a.x, a.y, a.w, m.height)) {
                let mut at = 0;
                for (w, col) in words {
                    let n = w.encode_utf16().count() as u32;
                    if let Some(b) = self.brush(*col) {
                        let _ = l.SetDrawingEffect(&b, DWRITE_TEXT_RANGE { startPosition: at, length: n });
                    }
                    at += n + 1;
                }
                if let Some(b) = self.brush(words.first().map_or(Color::WHITE, |w| w.1)) {
                    self.dc.DrawTextLayout(v2(a.x, a.y), &l, &b, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                }
            }
            m.height
        }
    }
    fn upload(&self, b: &Bitmap) -> Option<ID2D1Bitmap1> {
        let gen = self.gfx.generation();
        if let Some((g, x)) = b.gpu.borrow().as_ref() {
            if *g == gen {
                return Some(x.clone());
            }
        }
        let made = unsafe {
            self.dc.CreateBitmap(
                D2D_SIZE_U { width: b.w, height: b.h },
                Some(b.bgra.as_ptr() as _),
                b.w * 4,
                &D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    ..Default::default()
                },
            )
        }
        .ok()?;
        *b.gpu.borrow_mut() = Some((gen, made.clone()));
        Some(made)
    }
    /// The image covering `a` (cropped, never stretched), with rounded corners.
    pub fn image(&self, b: &Bitmap, a: Rect, radius: f32, opacity: f32) {
        if !self.sees(a) {
            return;
        }
        let Some(img) = self.upload(b) else { return };
        let k = (a.w / b.w as f32).max(a.h / b.h as f32);
        let (w, h) = (b.w as f32 * k, b.h as f32 * k);
        let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: a.cx() - w / 2.0, M32: a.cy() - h / 2.0 };
        unsafe {
            let props = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
            let bp = D2D1_BRUSH_PROPERTIES { opacity, transform: m };
            if let Ok(br) = self.dc.CreateBitmapBrush(&img, Some(&props), Some(&bp)) {
                self.dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r(a), radiusX: radius, radiusY: radius }, &br);
            }
        }
    }
    pub fn clip(&mut self, a: Rect) {
        unsafe { self.dc.PushAxisAlignedClip(&r(a), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) }
        self.clips.push(self.seen);
        let s = self.seen;
        let (x, y) = (s.x.max(a.x), s.y.max(a.y));
        self.seen = rect(x, y, (s.right().min(a.right()) - x).max(0.0), (s.bottom().min(a.bottom()) - y).max(0.0));
    }
    pub fn unclip(&mut self) {
        if let Some(s) = self.clips.pop() {
            self.seen = s;
            unsafe { self.dc.PopAxisAlignedClip() }
        }
    }
}

impl Drop for Painter<'_> {
    fn drop(&mut self) {
        while !self.clips.is_empty() {
            self.unclip();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_icon_can_be_read() {
        let n = |p| bits(p).len();
        assert_eq!((n("M6 6l12 12M18 6 6 18"), n("M4 9V4h5m6 0h5"), n("m5 12.500 4.500 4.500L19 7.500")), (11, 12, 8));
        assert_eq!(n("q-1 6-8.5.5"), 5);
        assert!(icon("play") != icon("nothing"));
    }
    #[test]
    fn arabic_begins_at_the_right() {
        assert!(leftwards("♪ أنا هنا") && !leftwards("Song أنا") && !leftwards("12"));
    }
}
