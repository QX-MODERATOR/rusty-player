//! The body of the window: what is behind it, blurred, in the shape of a phone. Windows itself rounds a
//! window only a little and draws a line in its own colour around it, so both are done here.
use std::ffi::c_void;
use tao::dpi::PhysicalSize;
use windows::{
    core::*,
    Win32::{Foundation::HWND, Graphics::Dwm::*, System::WinRT::Composition::ICompositorDesktopInterop, System::WinRT::*},
    UI::Composition::{Desktop::DesktopWindowTarget, *},
};
use windows_numerics::Vector2;

/// The corners, as in style.css.
const ROUND: f32 = 28.0;

pub struct Glass {
    /// What lies on the glass, for a window without a page.
    pub above: ContainerVisual,
    shape: CompositionRoundedRectangleGeometry,
    /// What is behind the window shows through it. Windows 10 cannot do that.
    pub frosted: bool,
    // They go when they are let go.
    _target: DesktopWindowTarget,
    _queue: windows::System::DispatcherQueueController,
}
impl Glass {
    /// Below what the page draws.
    pub fn new(window: isize) -> Result<Glass> {
        let hwnd = HWND(window as *mut c_void);
        let set = |what: DWMWINDOWATTRIBUTE, to: u32| unsafe { DwmSetWindowAttribute(hwnd, what, &to as *const _ as _, 4) };
        // Windows 10 knows neither, and has neither.
        let _ = set(DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE);
        let _ = set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND.0 as u32);
        let refused = cfg!(debug_assertions) && std::env::var_os("RUSTY_TEN").is_some();
        let frosted = !refused && set(DWMWA_USE_HOSTBACKDROPBRUSH, 1).is_ok();
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE };
        let queue = unsafe { CreateDispatcherQueueController(options)? };
        let c = Compositor::new()?;
        let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)? };
        let behind = c.CreateSpriteVisual()?;
        behind.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        if frosted {
            behind.SetBrush(&c.CreateHostBackdropBrush()?)?;
        }
        let shape = c.CreateRoundedRectangleGeometry()?;
        behind.SetClip(&c.CreateGeometricClipWithGeometry(&shape)?)?;
        let above = c.CreateContainerVisual()?;
        let all = c.CreateContainerVisual()?;
        all.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
        all.Children()?.InsertAtTop(&behind)?;
        all.Children()?.InsertAtTop(&above)?;
        target.SetRoot(&all)?;
        Ok(Glass { above, shape, frosted, _target: target, _queue: queue })
    }
    pub fn fit(&self, size: PhysicalSize<u32>, scale: f64, maximized: bool) -> Result<()> {
        // A little smaller than the page, or it would show around its corners.
        let (by, round) = if maximized { (0.0, 0.0) } else { (scale as f32, (ROUND - 1.0) * scale as f32) };
        self.shape.SetOffset(Vector2 { X: by, Y: by })?;
        self.shape.SetSize(Vector2 { X: size.width as f32 - by * 2.0, Y: size.height as f32 - by * 2.0 })?;
        self.shape.SetCornerRadius(Vector2 { X: round, Y: round })
    }
}
