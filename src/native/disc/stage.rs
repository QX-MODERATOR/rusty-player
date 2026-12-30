//! The record on the desktop in three dimensions. The graphics card sends a ray for every pixel (`stage.hlsl`);
//! here is what it has to know, and what moves by itself. One picture holds two parts beside each other: the light
//! on the wall, and what is in front of it, so that other things can lie between them.
use super::*;
use std::sync::{Arc, Mutex, OnceLock};
use windows::{
    core::{s, PCSTR},
    Win32::{
        Foundation::HMODULE,
        Graphics::{
            Direct3D::{Fxc::*, *},
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
        System::WinRT::Composition::ICompositorInterop,
    },
    UI::Composition::{CompositionStretch, SpriteVisual},
};

/// How far it leans towards the pointer, in radians.
const LEANS: f32 = 0.16;
const SPOTS: usize = 24;
const VALUES: usize = 7 + LAMPS + LAMPS / 4 + SPOTS;

/// What the graphics card runs. Reading it takes a while, so it happens once, and beside everything else.
type Code = std::result::Result<[Vec<u8>; 5], String>;
fn code() -> &'static Code {
    static CODE: OnceLock<Code> = OnceLock::new();
    CODE.get_or_init(|| {
        let text = include_str!("stage.hlsl");
        let one = |name: PCSTR, kind: PCSTR| unsafe {
            let (mut out, mut bad) = (None, None);
            let done = D3DCompile(text.as_ptr() as _, text.len(), None, None, None, name, kind, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &mut out, Some(&mut bad));
            let bytes = |b: &ID3DBlob| std::slice::from_raw_parts(b.GetBufferPointer() as *const u8, b.GetBufferSize()).to_vec();
            match (done, out) {
                (Ok(()), Some(b)) => Ok(bytes(&b)),
                (e, _) => Err(bad.map_or(format!("{e:?}"), |b| String::from_utf8_lossy(&bytes(&b)).into_owned())),
            }
        };
        Ok([one(s!("vs"), s!("vs_5_0"))?, one(s!("glow"), s!("ps_5_0"))?, one(s!("wide"), s!("ps_5_0"))?, one(s!("record"), s!("ps_5_0"))?, one(s!("needle"), s!("ps_5_0"))?])
    })
}
/// What all of them use on the graphics card. The driver takes some 40 MB for it.
struct Card {
    factory: IDXGIFactory6,
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vertex: ID3D11VertexShader,
    /// The light, small and in full size, the record, and the arm.
    pixel: [ID3D11PixelShader; 4],
    sampler: ID3D11SamplerState,
    blend: ID3D11BlendState,
}
// It is made by one thread and used by another one after that, never by both.
unsafe impl Send for Card {}
unsafe impl Sync for Card {}
enum Making {
    Nothing,
    Now,
    Done(Arc<Card>),
    Failed,
}
static CARD: Mutex<Making> = Mutex::new(Making::Nothing);
fn making() -> std::sync::MutexGuard<'static, Making> {
    CARD.lock().unwrap_or_else(|e| e.into_inner())
}
/// Whether a record can be made without waiting for the graphics card. If not it is asked, and the player hears of it.
pub fn ready(player: &EventLoopProxy<Action>) -> bool {
    let mut m = making();
    match *m {
        Making::Done(_) | Making::Failed => return true,
        Making::Now => return false,
        Making::Nothing => *m = Making::Now,
    }
    let player = player.clone();
    std::thread::spawn(move || {
        let made = Card::new();
        *making() = made.map_or(Making::Failed, |c| Making::Done(Arc::new(c)));
        let _ = player.send_event(Action::Look);
    });
    false
}
/// Give back what nobody uses.
pub fn release() {
    let mut m = making();
    if matches!(&*m, Making::Done(c) if Arc::strong_count(c) == 1) || matches!(*m, Making::Failed) {
        *m = Making::Nothing;
    }
}
/// The graphics card is another one now, or none.
pub fn lose() {
    *making() = Making::Nothing;
}
fn card() -> Win<Arc<Card>> {
    if let Making::Done(c) = &*making() {
        return Ok(c.clone());
    }
    let c = Arc::new(Card::new()?);
    *making() = Making::Done(c.clone());
    Ok(c)
}

/// What lies on the plate.
#[derive(Clone, Default)]
struct Face {
    grooves: Option<ID3D11ShaderResourceView>,
    cover: Option<ID3D11ShaderResourceView>,
    kept: Vec<(f32, f32)>,
}
/// One record goes and another comes: from above, or from the crate, so many units up or down.
struct Change {
    since: Instant,
    by: Option<f32>,
    old: Face,
}
/// What it looks like at a moment.
pub(super) struct Look<'a> {
    pub spin: f32,
    pub arm: f32,
    /// Somebody holds the arm or the record, so it follows at once.
    pub led: bool,
    pub lifted: bool,
    pub playing: bool,
    pub calm: bool,
    /// Where its light has to end before the edge: above, on the right and on the left.
    pub away: [bool; 3],
    pub accent: Color,
    pub heat: &'a [f32; 5],
    pub colours: &'a [[f32; 3]],
}
pub(super) struct Stage {
    pub light: SpriteVisual,
    pub solid: SpriteVisual,
    card: Arc<Card>,
    chain: IDXGISwapChain1,
    values: ID3D11Buffer,
    /// The light in half of its size, to draw on and to draw from.
    low: (ID3D11RenderTargetView, ID3D11ShaderResourceView),
    /// How large one of the two parts is, in pixels, and pixels in a unit.
    side: u32,
    scale: f32,
    face: Face,
    change: Option<Change>,
    begun: Instant,
    last: Instant,
    lean: (f32, f32),
    pub lean_to: (f32, f32),
    arm: f32,
    lift: f32,
    on: f32,
    /// The lamps go softly from the colours of one song to those of the next.
    colours: Vec<[f32; 3]>,
    /// Something is different, or still on its way.
    pub moves: bool,
}
impl Card {
    fn new() -> Win<Card> {
        let code = code().as_ref().map_err(|e| windows::core::Error::new(windows::Win32::Foundation::E_FAIL, e))?;
        unsafe {
            let factory: IDXGIFactory6 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
            // In a laptop with two of them the small one is enough, and the other one may sleep.
            let adapter: IDXGIAdapter1 = factory.EnumAdapterByGpuPreference(0, DXGI_GPU_PREFERENCE_MINIMUM_POWER)?;
            // Done by the processor it would cost too much; then the record stays flat.
            if adapter.GetDesc1()?.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                return Err(windows::core::Error::new(DXGI_ERROR_UNSUPPORTED, "there is no graphics card"));
            }
            let (mut device, mut context) = (None, None);
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
            D3D11CreateDevice(&adapter, D3D_DRIVER_TYPE_UNKNOWN, HMODULE::default(), flags, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))?;
            let (Some(device), Some(context)) = (device, context) else { return Err(windows::core::Error::empty()) };
            let (mut vertex, mut pixel) = (None, [None, None, None, None]);
            device.CreateVertexShader(&code[0], None, Some(&mut vertex))?;
            for (p, c) in pixel.iter_mut().zip(&code[1..]) {
                device.CreatePixelShader(c, None, Some(p))?;
            }
            let [Some(a), Some(b), Some(d), Some(e)] = pixel else { return Err(windows::core::Error::empty()) };
            let (edge, mut sampler) = (D3D11_TEXTURE_ADDRESS_CLAMP, None);
            let about = D3D11_SAMPLER_DESC { Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR, AddressU: edge, AddressV: edge, AddressW: edge, MaxLOD: f32::MAX, ..Default::default() };
            device.CreateSamplerState(&about, Some(&mut sampler))?;
            // One thing over the other, with colours that are multiplied already.
            let mut over = D3D11_BLEND_DESC::default();
            over.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let mut blend = None;
            device.CreateBlendState(&over, Some(&mut blend))?;
            let (Some(vertex), Some(sampler), Some(blend)) = (vertex, sampler, blend) else { return Err(windows::core::Error::empty()) };
            Ok(Card { factory, device, context, vertex, pixel: [a, b, d, e], sampler, blend })
        }
    }
}
fn half(side: u32) -> u32 {
    side.div_ceil(2)
}
fn low(device: &ID3D11Device, side: u32) -> Win<(ID3D11RenderTargetView, ID3D11ShaderResourceView)> {
    let about = D3D11_TEXTURE2D_DESC {
        Width: half(side),
        Height: half(side),
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        ..Default::default()
    };
    let (mut texture, mut to, mut from) = (None, None, None);
    unsafe {
        device.CreateTexture2D(&about, None, Some(&mut texture))?;
        let t = texture.ok_or_else(windows::core::Error::empty)?;
        device.CreateRenderTargetView(&t, None, Some(&mut to))?;
        device.CreateShaderResourceView(&t, None, Some(&mut from))?;
    }
    to.zip(from).ok_or_else(windows::core::Error::empty)
}
impl Stage {
    pub fn new(gfx: &Gfx, scale: f32, arm: f32) -> Win<Stage> {
        let card = card()?;
        let device = &card.device;
        unsafe {
            let side = (LIGHT * scale).ceil() as u32;
            let about = DXGI_SWAP_CHAIN_DESC1 {
                Width: side * 2,
                Height: side,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                ..Default::default()
            };
            let chain = card.factory.CreateSwapChainForComposition(device, &about, None)?;
            let c = &gfx.compositor;
            let surface = c.cast::<ICompositorInterop>()?.CreateCompositionSurfaceForSwapChain(&chain)?;
            let part = || -> Win<SpriteVisual> {
                let (v, b) = (c.CreateSpriteVisual()?, c.CreateSurfaceBrushWithSurface(&surface)?);
                b.SetStretch(CompositionStretch::None)?;
                b.SetHorizontalAlignmentRatio(0.0)?;
                b.SetVerticalAlignmentRatio(0.0)?;
                v.SetBrush(&b)?;
                Ok(v)
            };
            let (light, solid) = (part()?, part()?);
            let about = D3D11_BUFFER_DESC { ByteWidth: VALUES as u32 * 16, Usage: D3D11_USAGE_DEFAULT, BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32, ..Default::default() };
            let mut values = None;
            device.CreateBuffer(&about, None, Some(&mut values))?;
            let Some(values) = values else { return Err(windows::core::Error::empty()) };
            let now = Instant::now();
            let stage = Stage {
                light,
                solid,
                low: low(device, side)?,
                card,
                chain,
                values,
                side,
                scale,
                face: Face::default(),
                change: None,
                begun: now,
                last: now,
                lean: (0.0, 0.0),
                lean_to: (0.0, 0.0),
                arm,
                lift: 0.0,
                on: 0.0,
                colours: vec![],
                moves: true,
            };
            stage.lay()?;
            Ok(stage)
        }
    }
    /// Whether it was made a moment ago, so making another one is no help.
    pub fn fresh(&self) -> bool {
        self.begun.elapsed().as_secs() < 20
    }
    fn lay(&self) -> Win<()> {
        let side = self.side as f32;
        for (v, x) in [(&self.light, 0.0), (&self.solid, -side)] {
            v.SetSize(Vector2 { X: side, Y: side })?;
            v.Brush()?.cast::<windows::UI::Composition::CompositionSurfaceBrush>()?.SetOffset(Vector2 { X: x, Y: 0.0 })?;
        }
        Ok(())
    }
    pub fn scale(&self) -> f32 {
        self.scale
    }
    /// For this many pixels.
    pub fn resize(&mut self, scale: f32) -> Win<()> {
        self.moves = true;
        if scale == self.scale {
            return Ok(());
        }
        (self.scale, self.side) = (scale, (LIGHT * scale).ceil() as u32);
        unsafe {
            self.card.context.ClearState();
            self.low = low(&self.card.device, self.side)?;
            self.chain.ResizeBuffers(0, self.side * 2, self.side, DXGI_FORMAT_UNKNOWN, DXGI_SWAP_CHAIN_FLAG(0))?;
        }
        self.lay()
    }
    fn texture(&self, b: &Bitmap) -> Win<Option<ID3D11ShaderResourceView>> {
        let about = D3D11_TEXTURE2D_DESC {
            Width: b.w,
            Height: b.h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_IMMUTABLE,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            ..Default::default()
        };
        let data = D3D11_SUBRESOURCE_DATA { pSysMem: b.bgra.as_ptr() as _, SysMemPitch: b.w * 4, SysMemSlicePitch: 0 };
        let (mut texture, mut view) = (None, None);
        unsafe {
            self.card.device.CreateTexture2D(&about, Some(&data), Some(&mut texture))?;
            if let Some(t) = &texture {
                self.card.device.CreateShaderResourceView(t, None, Some(&mut view))?;
            }
        }
        Ok(view)
    }
    /// What the record looks like from now on.
    pub fn dress(&mut self, grooves: &Bitmap, cover: Option<&Bitmap>, mut kept: Vec<(f32, f32)>) {
        let made = || -> Win<_> { Ok((self.texture(grooves)?, cover.map(|c| self.texture(c)).transpose()?.flatten())) };
        match made() {
            Ok((grooves, cover)) => {
                kept.truncate(SPOTS);
                self.face = Face { grooves, cover, kept };
            }
            Err(e) => eprintln!("Cannot draw the record on the desktop {e}"),
        }
        self.moves = true;
    }
    /// Another one comes; `dress` says which.
    pub fn change(&mut self, by: Option<f32>, calm: bool) {
        self.change = (!calm && self.face.grooves.is_some()).then(|| Change { since: Instant::now(), by, old: std::mem::take(&mut self.face) });
        self.moves = true;
    }
    /// Where the pointer is, seen from the middle of the record.
    pub fn point(&mut self, x: f32, y: f32) {
        // Far away it does not care.
        let near = 1.0 - smooth(x.hypot(y), 260.0, 900.0);
        let part = |v: f32| (v / 150.0).clamp(-1.0, 1.0) * near * LEANS;
        let to = (part(x), -part(y));
        self.moves |= to != self.lean_to;
        self.lean_to = to;
    }
    /// The records with their places: which, where, and how much of it can be seen.
    fn records(&mut self) -> Vec<(Face, [f32; 4])> {
        let mut all = vec![];
        let mut here = [0.0, 0.0, 0.0, 1.0];
        if let Some(c) = &self.change {
            let t = c.since.elapsed().as_secs_f32();
            let (old, new, end) = match c.by {
                None => {
                    let (go, come) = (smooth(t, 0.1, 0.62), ((t - 0.4) / 0.62).clamp(0.0, 1.0));
                    // It is taken up first, and the new one falls and settles.
                    let up = (1.0 - come).powi(3);
                    ([92.0 * go * go, -14.0 * go, 46.0 * smooth(t, 0.0, 0.34), 1.0 - smooth(t, 0.4, 0.62)], [0.0, -10.0 * up, 95.0 * up, smooth(come, 0.0, 0.35)], 1.05)
                }
                Some(by) => {
                    let k = 1.0 - (1.0 - (t / 0.3).min(1.0)).powi(3);
                    ([0.0, -by * k, -6.0 * k, 1.0 - k], [0.0, by * (1.0 - k), 14.0 * (1.0 - k), k], 0.3)
                }
            };
            if t < end {
                all.push((c.old.clone(), old));
                here = new;
            } else {
                self.change = None;
            }
        }
        all.push((self.face.clone(), here));
        all
    }
    /// The next picture.
    pub fn draw(&mut self, look: &Look) -> Win<()> {
        let time = std::mem::replace(&mut self.last, Instant::now()).elapsed().as_secs_f32().min(0.05);
        let now = self.begun.elapsed().as_secs_f32();
        let to = |v: &mut f32, goal: f32, pace: f32| {
            *v = if look.calm { goal } else { *v + (goal - *v) * (1.0 - (-time / pace).exp()) };
            let far = (goal - *v).abs();
            if far < 0.0015 {
                *v = goal;
            }
            far >= 0.0015
        };
        let mut moves = false;
        let lean = if look.calm { (0.0, 0.0) } else { self.lean_to };
        moves |= to(&mut self.lean.0, lean.0, 0.16) | to(&mut self.lean.1, lean.1, 0.16);
        // It is lifted, swings, and is put down.
        let far = (look.arm - self.arm).abs();
        let up = if look.lifted {
            9.0
        } else if far > 1.5 {
            7.0
        } else {
            0.0
        };
        moves |= to(&mut self.lift, up, 0.12);
        let pace = if look.led { 0.02 } else { 0.2 };
        if far < 1.5 || look.led || self.lift > 2.5 {
            moves |= to(&mut self.arm, look.arm, pace);
        } else {
            moves = true;
        }
        moves |= to(&mut self.on, if look.playing { 1.0 } else { 0.45 }, 0.45);

        let mut all = [[0f32; 4]; VALUES];
        // A little sway keeps the light on it alive.
        let sway = if look.calm || !look.playing { (0.0, 0.0) } else { ((now * 0.43).sin() * 0.018, (now * 0.31).cos() * 0.014) };
        // One looks at it a little from below.
        let lean = (self.lean.0 + sway.0 - 0.03, self.lean.1 + sway.1 - 0.1);
        let high = 24.0 + 17.0 * look.heat[0];
        all[2] = [lean.0, lean.1, look.spin.to_radians(), 0.0];
        all[3] = [self.arm.to_radians(), self.lift, self.on, high];
        all[4] = [-120.0 + lean.0 * 260.0, -175.0 - lean.1 * 260.0, 215.0, 0.0];
        all[6] = [look.heat[0], look.heat[4], look.away.iter().enumerate().map(|(i, a)| ((*a as u8) << i) as f32).sum::<f32>(), look.heat.iter().sum::<f32>() / 5.0];
        if self.colours.is_empty() {
            self.colours = look.colours.to_vec();
        }
        for (v, goal) in self.colours.iter_mut().flatten().zip(look.colours.iter().flatten()) {
            moves |= to(v, *goal, 0.45);
        }
        for (i, c) in self.colours.iter().take(LAMPS).enumerate() {
            let (y, x) = (i as f32 * TAU / LAMPS as f32).sin_cos();
            let near: f32 = (1..5).map(|b| share(b, x, y) * look.heat[b]).sum();
            all[7 + i] = [c[0] * c[0], c[1] * c[1], c[2] * c[2], 0.055 + 0.16 * look.heat[0]];
            all[7 + LAMPS + i / 4][i % 4] = near.min(1.6) * 0.62;
        }
        let records = self.records();
        moves |= self.change.is_some();
        self.moves = moves;

        unsafe {
            let c = &self.card.context.clone();
            let back: ID3D11Texture2D = self.chain.GetBuffer(0)?;
            let mut target = None;
            self.card.device.CreateRenderTargetView(&back, None, Some(&mut target))?;
            c.OMSetBlendState(&self.card.blend, None, u32::MAX);
            c.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            c.VSSetShader(&self.card.vertex, None);
            c.PSSetConstantBuffers(0, Some(&[Some(self.values.clone())]));
            c.PSSetSamplers(0, Some(&[Some(self.card.sampler.clone())]));
            let side = self.side as f32;
            let (k, small) = (half(self.side) as f32 / LIGHT, half(self.side) as f32);
            c.PSSetShaderResources(0, Some(&[None, None]));
            c.ClearRenderTargetView(&self.low.0, &[0.0; 4]);
            c.OMSetRenderTargets(Some(&[Some(self.low.0.clone())]), None);
            self.pass(&mut all, 0, (0.0, small, k), now);
            if let Some(t) = &target {
                c.ClearRenderTargetView(t, &[0.0; 4]);
            }
            c.OMSetRenderTargets(Some(&[target]), None);
            c.PSSetShaderResources(0, Some(&[Some(self.low.1.clone()), None]));
            self.pass(&mut all, 1, (0.0, side, self.scale), now);
            for (face, pose) in &records {
                all[1] = *pose;
                all[2][3] = face.kept.len() as f32;
                all[5] = [look.accent.r, look.accent.g, look.accent.b, face.cover.is_some() as u8 as f32];
                for (to, (x, y)) in all[7 + LAMPS + LAMPS / 4..].iter_mut().zip(&face.kept) {
                    *to = [*x, *y, 0.0, 0.0];
                }
                c.PSSetShaderResources(0, Some(&[face.grooves.clone(), face.cover.clone()]));
                self.pass(&mut all, 2, (side, side, self.scale), now);
            }
            self.pass(&mut all, 3, (side, side, self.scale), now);
            self.chain.Present(0, DXGI_PRESENT(0)).ok()
        }
    }
    fn pass(&self, all: &mut [[f32; 4]; VALUES], which: usize, (x, side, scale): (f32, f32, f32), now: f32) {
        let c = &self.card.context;
        all[0] = [x, 0.0, scale, now % 1000.0];
        unsafe {
            c.UpdateSubresource(&self.values, 0, None, all.as_ptr() as _, 0, 0);
            c.RSSetViewports(Some(&[D3D11_VIEWPORT { TopLeftX: x, TopLeftY: 0.0, Width: side, Height: side, MinDepth: 0.0, MaxDepth: 1.0 }]));
            c.PSSetShader(&self.card.pixel[which], None);
            c.Draw(3, 0);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use windows::{
        System::DispatcherQueueController,
        Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT},
        UI::Composition::Compositor,
    };
    fn queue() -> DispatcherQueueController {
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
        unsafe { CreateDispatcherQueueController(options).unwrap() }
    }
    /// What is on the picture that comes next, which is the one before the last.
    fn seen(s: &Stage) -> Vec<u8> {
        unsafe {
            let back: ID3D11Texture2D = s.chain.GetBuffer(0).unwrap();
            let mut about = D3D11_TEXTURE2D_DESC::default();
            back.GetDesc(&mut about);
            (about.Usage, about.BindFlags, about.CPUAccessFlags, about.MiscFlags) = (D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ.0 as u32, 0);
            let mut copy = None;
            s.card.device.CreateTexture2D(&about, None, Some(&mut copy)).unwrap();
            let (copy, mut map) = (copy.unwrap(), D3D11_MAPPED_SUBRESOURCE::default());
            s.card.context.CopyResource(&copy, &back);
            s.card.context.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut map)).unwrap();
            (0..about.Height as usize).flat_map(|y| std::slice::from_raw_parts((map.pData as *const u8).add(y * map.RowPitch as usize), about.Width as usize * 4).to_vec()).collect()
        }
    }
    /// Pictures of it, to look at: `RUSTY_PICS` is a folder, `RUSTY_COVER` a picture of 256 by 256 pixels as BGRA.
    #[test]
    #[ignore = "needs a graphics card and eyes"]
    fn look_at_it() {
        let dir = PathBuf::from(std::env::var("RUSTY_PICS").unwrap());
        let _queue = queue();
        let gfx = Gfx::new(Compositor::new().unwrap()).unwrap();
        let cover = std::env::var("RUSTY_COVER").ok().map(|p| Bitmap::new(256, 256, fs::read(p).unwrap()));
        let accent = rgb(0xffab66);
        let colours = colours(cover.as_deref(), accent);
        let loud: Vec<f32> = (0..1000).map(|i| (0.45 + 0.4 * (i as f32 * 0.021).sin() * (i as f32 * 0.0047).cos() + 0.15 * drift(i as f64 * 0.7)).clamp(0.0, 1.0)).collect();
        let shots = [
            ("quiet", 1.5, (0.0, 0.0), [0.1; 5], 0.0, true),
            ("beat", 1.5, (0.0, 0.0), [1.0, 0.7, 0.5, 0.4, 0.6], 0.0, true),
            ("left", 1.5, (-150.0, 60.0), [0.5; 5], 0.0, true),
            ("large", 4.0, (0.0, 0.0), [0.6; 5], 0.0, true),
            ("largest", 4.0, (150.0, -100.0), [0.9, 0.8, 0.3, 0.7, 0.9], 0.0, true),
            ("change", 1.5, (0.0, 0.0), [0.4; 5], 0.5, false),
        ];
        for (name, scale, to, heat, wait, playing) in shots {
            let arm = if playing { angle_at(0.4) } else { REST };
            let mut s = Stage::new(&gfx, scale, arm).unwrap();
            let grooves = cut(scale * 1.5, Some(&loud));
            s.dress(&grooves, cover.as_deref(), vec![spot_at(0.3)]);
            if wait > 0.0 {
                s.change(None, false);
                s.dress(&grooves, None, vec![]);
                std::thread::sleep(Duration::from_secs_f32(wait));
            }
            s.point(to.0, to.1);
            let begun = Instant::now();
            for i in 0..if wait > 0.0 { 3 } else { 90 } {
                s.last = Instant::now() - Duration::from_millis(16);
                let look = Look { spin: 40.0 + i as f32, arm, led: false, lifted: false, playing, calm: false, away: [false; 3], accent, heat: &heat, colours: &colours };
                s.draw(&look).unwrap();
            }
            let px = seen(&s);
            println!("{name} {} {:.2} ms", s.side, begun.elapsed().as_secs_f32() * 1000.0 / 90.0);
            fs::write(dir.join(format!("{name}.{}", s.side)), px).unwrap();
        }
    }
    #[test]
    fn the_card_understands_it() {
        if let Err(e) = code() {
            panic!("{e}");
        }
    }
}
