//! Video rendering through the mpv OpenGL render API.

use std::ffi::{CStr, CString, c_void};
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::sync::Arc;

use glow::HasContext;
use libmpv2::Mpv;
use libmpv2::render::{OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType};
use raw_window_handle::{DisplayHandle, RawDisplayHandle};

#[cfg(target_os = "android")]
use crate::android::GlGuard;
use crate::error::describe;
use crate::{Player, PlayerError, VideoOutput};

type GetProcAddress<'a> = &'a dyn Fn(&CStr) -> *const c_void;

/// Points at the `get_proc_address` given to [`VideoRenderer::new`], which
/// only lives during that call.
struct GlLoader(*const c_void);

fn load_gl_symbol(loader: &GlLoader, name: &str) -> *mut c_void {
    let Ok(name) = CString::new(name) else {
        return std::ptr::null_mut();
    };
    // SAFETY: `loader.0` points at the `get_proc_address` argument of
    // `VideoRenderer::new`, alive for the whole call. mpv resolves every GL
    // symbol inside `mpv_render_context_create`, and libmpv2 frees the loader
    // as soon as that returns, so this never runs once `new` has returned.
    let get_proc_address = unsafe { *loader.0.cast::<GetProcAddress<'_>>() };
    get_proc_address(&name).cast_mut()
}

/// Draws the video of a [`Player`] into the current OpenGL framebuffer.
///
/// A `VideoRenderer` must be created, used and dropped on the thread where
/// the OpenGL context is current, while it is current. With Slint, that means
/// creating it in `RenderingState::RenderingSetup`, calling [`render`] in
/// `BeforeRendering`, [`report_swap`] in `AfterRendering`, and dropping it in
/// `RenderingTeardown`. The `get_proc_address` function Slint provides is only
/// valid inside those callbacks, and the type is not `Send`, which keeps it on
/// that thread.
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<oxyfin_player::VideoRenderer>();
/// ```
///
/// The renderer keeps the mpv core alive, and dropping it frees its render
/// context before the core can be destroyed. Rendering and loading are
/// independent: a renderer can be dropped and created again (for example when
/// the window is hidden and shown) without reloading the media.
///
/// [`render`]: VideoRenderer::render
/// [`report_swap`]: VideoRenderer::report_swap
pub struct VideoRenderer {
    // Dropped by hand, before the `Arc` that keeps the core it borrows alive.
    ctx: ManuallyDrop<RenderContext<'static>>,
    gl: glow::Context,
    platform: Option<GlPlatform>,
    _mpv: Arc<Mpv>,
    _not_send: PhantomData<*const ()>,
}

impl VideoRenderer {
    /// Creates a renderer for `player`.
    ///
    /// Must be called on the thread where the OpenGL context is current,
    /// while it is current (see the type documentation).
    ///
    /// `get_proc_address` resolves OpenGL symbols of the current context; it
    /// is only used during this call. `display` is the native display of the
    /// window: a Wayland or Xlib display lets mpv decode straight into GPU
    /// memory, any other display is ignored. mpv keeps using it after this
    /// call, so the display must outlive the renderer, which holds for the
    /// display of the window being rendered to.
    ///
    /// If a media is already loaded with no video track selected, its default
    /// (or first) video track is selected again: mpv disables video when it
    /// has no render context, while loading or when the previous renderer was
    /// dropped during playback. The selection lasts for that media only. When
    /// the media is loaded and has not ended, the player then seeks exactly to
    /// its current position: video comes back once the frame there is decoded,
    /// instead of once the decoder has caught up with audio that kept playing.
    /// That seek reports [`Seeking`](crate::PlayerEvent::Seeking) and
    /// [`Seeked`](crate::PlayerEvent::Seeked), and audio waits for the frame.
    /// It is best effort: when it fails (for example on a stream that cannot
    /// seek), the renderer is still returned and video comes back later.
    ///
    /// Fails with [`PlayerError::Render`] when the player was created with
    /// [`VideoOutput::None`] or when mpv cannot create the render context, and
    /// with the error of the track list or of the `vid` property when the
    /// video track cannot be selected again; the renderer is then dropped.
    pub fn new(
        player: &Player,
        get_proc_address: &dyn Fn(&CStr) -> *const c_void,
        display: Option<DisplayHandle<'_>>,
    ) -> Result<Self, PlayerError> {
        if player.video_output() == VideoOutput::None {
            return Err(PlayerError::Render(
                "the player has no embedded video output".to_owned(),
            ));
        }
        let mpv = Arc::clone(player.mpv());

        // SAFETY: the caller made the OpenGL context current on this thread
        // (type contract), and `get_proc_address` resolves its symbols.
        let gl = unsafe { glow::Context::from_loader_function_cstr(get_proc_address) };

        let raw_display = display.map(|display| display.as_raw());
        let platform = gl_platform(raw_display, egl_context_current);

        let loader = GlLoader((&raw const get_proc_address).cast());
        let mut params = vec![
            RenderParam::ApiType(RenderParamApiType::OpenGl),
            RenderParam::InitParams(OpenGLInitParams {
                get_proc_address: load_gl_symbol,
                ctx: loader,
            }),
        ];
        if let Some(display) = raw_display.and_then(native_display) {
            params.push(display);
        }

        // SAFETY: the `Mpv` lives in the heap allocation of the `Arc`, which
        // never moves and is kept alive by the `_mpv` field of the returned
        // renderer. Dropping the renderer frees the context first, so the borrow
        // never outlives the core.
        let core: &'static Mpv = unsafe { &*Arc::as_ptr(&mpv) };
        let ctx = {
            #[cfg(target_os = "android")]
            let _state = GlGuard::new(&gl);
            core.create_render_context(params)
                .map_err(|e| PlayerError::Render(describe(&e)))?
        };

        let renderer = Self {
            ctx: ManuallyDrop::new(ctx),
            gl,
            platform,
            _mpv: mpv,
            _not_send: PhantomData,
        };
        player.restore_video()?;
        Ok(renderer)
    }

    /// Draws the latest video frame into the framebuffer currently bound for
    /// drawing, at `width` x `height` physical pixels.
    ///
    /// The previous frame is drawn again when there is no new one, so this
    /// can be called on every redraw of the window.
    pub fn render(&self, width: u32, height: u32) -> Result<(), PlayerError> {
        let width = i32::try_from(width).map_err(|e| PlayerError::Render(e.to_string()))?;
        let height = i32::try_from(height).map_err(|e| PlayerError::Render(e.to_string()))?;
        #[cfg(target_os = "android")]
        let _state = GlGuard::new(&self.gl);
        self.ctx
            .update()
            .map_err(|e| PlayerError::Render(describe(&e)))?;
        // SAFETY: the OpenGL context `gl` was loaded from is current on this
        // thread (type contract), and reading an integer state has no other
        // requirement.
        let fbo = unsafe { self.gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) };
        self.ctx
            .render::<()>(fbo, width, height, true)
            .map_err(|e| PlayerError::Render(describe(&e)))
    }

    /// Describes the OpenGL implementation the video is drawn with, such as
    /// `NVIDIA Corporation, NVIDIA GeForce RTX 3060/PCIe/SSE2, 4.6.0 NVIDIA 560.94`.
    pub fn gl_description(&self) -> String {
        let read = |name| {
            // SAFETY: the OpenGL context `gl` was loaded from is current on
            // this thread (type contract), and reading a string has no other
            // requirement.
            unsafe { self.gl.get_parameter_string(name) }
        };
        format!(
            "{}, {}, {}",
            read(glow::VENDOR),
            read(glow::RENDERER),
            read(glow::VERSION)
        )
    }

    /// The platform interface that created the OpenGL context, when it is
    /// known. On X11, mpv only decodes straight into GPU memory with EGL.
    pub fn gl_platform(&self) -> Option<GlPlatform> {
        self.platform
    }

    /// Tells mpv that the frame was presented. Call it after the buffers are
    /// swapped.
    pub fn report_swap(&self) {
        self.ctx.report_swap();
    }

    /// Sets the function called when mpv has a new frame to draw, typically to
    /// request a redraw of the window.
    ///
    /// It runs on an mpv thread and must not call into the player. It must not
    /// panic either: it runs inside an `extern "C"` wrapper, so a panic aborts
    /// the process.
    pub fn set_update_callback(&mut self, callback: impl Fn() + Send + 'static) {
        self.ctx.set_update_callback(callback);
    }
}

impl Drop for VideoRenderer {
    fn drop(&mut self) {
        // libmpv2 frees the update callback before the render context, so mpv
        // could still call it; a capture-free callback has nothing to free.
        self.ctx.set_update_callback(|| {});
        #[cfg(target_os = "android")]
        let _state = GlGuard::new(&self.gl);
        // SAFETY: nothing uses the context after this, the only place that drops it.
        unsafe { ManuallyDrop::drop(&mut self.ctx) };
    }
}

/// The platform interface behind an OpenGL context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GlPlatform {
    /// EGL, used on Wayland and, when available, on X11.
    Egl,
    /// GLX, the X11 interface mpv cannot import hardware frames into.
    Glx,
    /// WGL, on Windows.
    Wgl,
    /// CGL, on macOS.
    Cgl,
}

impl std::fmt::Display for GlPlatform {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Egl => "EGL",
            Self::Glx => "GLX",
            Self::Wgl => "WGL",
            Self::Cgl => "CGL",
        })
    }
}

/// The platform interface of the OpenGL context current on this thread, for a
/// window on `display`. Call it while the window's context is current, as in
/// Slint's rendering notifier.
pub fn current_gl_platform(display: Option<DisplayHandle<'_>>) -> Option<GlPlatform> {
    gl_platform(display.map(|display| display.as_raw()), egl_context_current)
}

fn gl_platform(
    display: Option<RawDisplayHandle>,
    egl_current: impl FnOnce() -> bool,
) -> Option<GlPlatform> {
    match display? {
        RawDisplayHandle::Wayland(_) => Some(GlPlatform::Egl),
        RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => Some(if egl_current() {
            GlPlatform::Egl
        } else {
            GlPlatform::Glx
        }),
        RawDisplayHandle::Windows(_) => Some(GlPlatform::Wgl),
        RawDisplayHandle::AppKit(_) => Some(GlPlatform::Cgl),
        _ => None,
    }
}

/// The windowing system of a window on `display`, for logs.
pub fn window_system(display: Option<DisplayHandle<'_>>) -> Option<&'static str> {
    window_system_of(display?.as_raw())
}

fn window_system_of(display: RawDisplayHandle) -> Option<&'static str> {
    match display {
        RawDisplayHandle::Wayland(_) => Some("Wayland"),
        RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_) => Some("X11"),
        RawDisplayHandle::Windows(_) => Some("Windows"),
        RawDisplayHandle::AppKit(_) => Some("macOS"),
        _ => None,
    }
}

/// Whether an EGL context is current on this thread. libEGL is only looked
/// up, never loaded: when no one loaded it, no EGL context can be current.
#[cfg(all(unix, not(target_vendor = "apple")))]
fn egl_context_current() -> bool {
    type GetCurrentContext = unsafe extern "C" fn() -> *mut c_void;
    [c"libEGL.so.1", c"libEGL.so"].iter().any(|name| {
        // SAFETY: `RTLD_NOLOAD` only returns a library that is already loaded,
        // so no initialisation code runs. `eglGetCurrentContext` takes no
        // argument and has this signature in every EGL version, and the handle
        // is released after the call while its owner keeps the library loaded.
        unsafe {
            let handle = libc::dlopen(name.as_ptr(), libc::RTLD_LAZY | libc::RTLD_NOLOAD);
            if handle.is_null() {
                return false;
            }
            let symbol = libc::dlsym(handle, c"eglGetCurrentContext".as_ptr());
            let current = !symbol.is_null() && {
                let get = std::mem::transmute::<*mut c_void, GetCurrentContext>(symbol);
                !get().is_null()
            };
            libc::dlclose(handle);
            current
        }
    })
}

#[cfg(not(all(unix, not(target_vendor = "apple"))))]
fn egl_context_current() -> bool {
    false
}

fn native_display(display: RawDisplayHandle) -> Option<RenderParam<GlLoader>> {
    match display {
        RawDisplayHandle::Wayland(handle) => Some(RenderParam::WaylandDisplay(
            handle.display.as_ptr().cast_const(),
        )),
        RawDisplayHandle::Xlib(handle) => handle
            .display
            .map(|display| RenderParam::X11Display(display.as_ptr().cast_const())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::ptr::NonNull;

    use raw_window_handle::{
        AppKitDisplayHandle, WaylandDisplayHandle, WebDisplayHandle, WindowsDisplayHandle,
        XcbDisplayHandle, XlibDisplayHandle,
    };

    use super::*;

    fn xlib() -> RawDisplayHandle {
        RawDisplayHandle::Xlib(XlibDisplayHandle::new(Some(NonNull::dangling()), 0))
    }

    #[test]
    fn x11_reports_the_interface_of_the_current_context() {
        assert_eq!(gl_platform(Some(xlib()), || true), Some(GlPlatform::Egl));
        assert_eq!(gl_platform(Some(xlib()), || false), Some(GlPlatform::Glx));
        let xcb = RawDisplayHandle::Xcb(XcbDisplayHandle::new(Some(NonNull::dangling()), 0));
        assert_eq!(gl_platform(Some(xcb), || false), Some(GlPlatform::Glx));
    }

    #[test]
    fn other_displays_have_a_single_interface() {
        let wayland = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(NonNull::dangling()));
        let unexpected = || panic!("only X11 asks which context is current");
        assert_eq!(
            gl_platform(Some(wayland), unexpected),
            Some(GlPlatform::Egl)
        );
        let windows = RawDisplayHandle::Windows(WindowsDisplayHandle::new());
        assert_eq!(
            gl_platform(Some(windows), unexpected),
            Some(GlPlatform::Wgl)
        );
        let appkit = RawDisplayHandle::AppKit(AppKitDisplayHandle::new());
        assert_eq!(gl_platform(Some(appkit), unexpected), Some(GlPlatform::Cgl));
        let web = RawDisplayHandle::Web(WebDisplayHandle::new());
        assert_eq!(gl_platform(Some(web), unexpected), None);
        assert_eq!(gl_platform(None, unexpected), None);
    }

    #[test]
    fn the_window_system_follows_the_display() {
        let xcb = RawDisplayHandle::Xcb(XcbDisplayHandle::new(Some(NonNull::dangling()), 0));
        let wayland = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(NonNull::dangling()));
        let windows = RawDisplayHandle::Windows(WindowsDisplayHandle::new());
        let appkit = RawDisplayHandle::AppKit(AppKitDisplayHandle::new());
        let web = RawDisplayHandle::Web(WebDisplayHandle::new());
        assert_eq!(window_system_of(xlib()), Some("X11"));
        assert_eq!(window_system_of(xcb), Some("X11"));
        assert_eq!(window_system_of(wayland), Some("Wayland"));
        assert_eq!(window_system_of(windows), Some("Windows"));
        assert_eq!(window_system_of(appkit), Some("macOS"));
        assert_eq!(window_system_of(web), None);
    }

    #[test]
    fn no_egl_context_is_current_without_one() {
        assert!(!egl_context_current());
        assert_eq!(current_gl_platform(None), None);
    }

    #[test]
    fn interfaces_are_named_as_in_the_logs() {
        let names = [
            GlPlatform::Egl,
            GlPlatform::Glx,
            GlPlatform::Wgl,
            GlPlatform::Cgl,
        ]
        .map(|platform| platform.to_string());
        assert_eq!(names, ["EGL", "GLX", "WGL", "CGL"]);
    }
}
