//! Looks up OpenGL functions for libmpv and reads the state of the GL context
//! GTK makes current before each draw.

use anyhow::{Context, Result};
use libloading::Library;
use std::ffi::{CStr, CString, c_char, c_void};

type GetProcAddress = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type GetIntegerv = unsafe extern "C" fn(u32, *mut i32);

const GL_VIEWPORT: u32 = 0x0BA2;
const GL_DRAW_FRAMEBUFFER_BINDING: u32 = 0x8CA6;

pub struct GlLoader {
    _library: Library,
    get_proc_address: GetProcAddress,
    get_integerv: GetIntegerv,
}

impl GlLoader {
    /// GTK draws with EGL on Wayland and, by default, on X11. GLX is only the
    /// fallback for X11 systems without EGL.
    pub fn load() -> Result<Self> {
        let (library, get_proc_address) =
            open("libEGL.so.1", c"eglGetProcAddress").or_else(|egl_error| {
                open("libGL.so.1", c"glXGetProcAddressARB")
                    .with_context(|| format!("EGL unavailable ({egl_error:#}), GLX too"))
            })?;
        // SAFETY: `get_proc_address` comes from the EGL or GLX library held in
        // `library`, and the name is a valid NUL-terminated string.
        let address = unsafe { get_proc_address(c"glGetIntegerv".as_ptr()) };
        anyhow::ensure!(!address.is_null(), "OpenGL has no glGetIntegerv");
        // SAFETY: glGetIntegerv has this signature in every OpenGL and OpenGL ES version.
        let get_integerv = unsafe { std::mem::transmute::<*mut c_void, GetIntegerv>(address) };
        Ok(Self {
            _library: library,
            get_proc_address,
            get_integerv,
        })
    }

    pub fn proc_address(&self, name: &str) -> *mut c_void {
        match CString::new(name) {
            // SAFETY: the library is loaded for as long as `self` lives, and the
            // name is a valid NUL-terminated string.
            Ok(name) => unsafe { (self.get_proc_address)(name.as_ptr()) },
            Err(_) => std::ptr::null_mut(),
        }
    }

    /// Size in pixels of the framebuffer being drawn. Must be called with a GL
    /// context current.
    pub fn viewport_size(&self) -> (i32, i32) {
        let mut viewport = [0; 4];
        // SAFETY: GL_VIEWPORT writes exactly four integers, and the caller has a
        // GL context current.
        unsafe { (self.get_integerv)(GL_VIEWPORT, viewport.as_mut_ptr()) };
        (viewport[2], viewport[3])
    }

    /// Framebuffer GTK bound for this draw. Must be called with a GL context
    /// current.
    pub fn draw_framebuffer(&self) -> i32 {
        let mut framebuffer = 0;
        // SAFETY: GL_DRAW_FRAMEBUFFER_BINDING writes exactly one integer, and the
        // caller has a GL context current.
        unsafe { (self.get_integerv)(GL_DRAW_FRAMEBUFFER_BINDING, &mut framebuffer) };
        framebuffer
    }
}

fn open(library_name: &str, symbol: &CStr) -> Result<(Library, GetProcAddress)> {
    // SAFETY: the EGL and GLX libraries have no initialisation side effects
    // beyond registering themselves, and GTK has already loaded the one it uses.
    let library = unsafe { Library::new(library_name) }
        .with_context(|| format!("cannot load {library_name}"))?;
    // SAFETY: eglGetProcAddress and glXGetProcAddressARB both take a C string
    // and return a function pointer.
    let get_proc_address = unsafe { library.get::<GetProcAddress>(symbol.to_bytes_with_nul()) }
        .map(|symbol| *symbol)
        .with_context(|| format!("{library_name} has no {symbol:?}"))?;
    Ok((library, get_proc_address))
}
