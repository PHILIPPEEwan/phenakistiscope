//! Draws mpv's video into a GTK widget with libmpv's OpenGL render API, so
//! regular GTK widgets can be overlaid on the video.

use crate::gl::GlLoader;
use crate::player::Player;
use anyhow::{Context, Result};
use gtk::glib;
use gtk::prelude::*;
use libmpv2::render::{
    OpenGLInitParams, RenderContext, RenderParam, RenderParamApiType, mpv_render_update,
};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::Arc;

pub struct VideoView {
    area: gtk::GLArea,
    renderer: Rc<RefCell<Option<Renderer>>>,
    failed: Rc<Cell<bool>>,
}

impl VideoView {
    /// `on_ready` runs each time the video can be drawn again: when the widget
    /// first shows, and if it was taken off screen and back. mpv disables
    /// video for any file loaded while the video can't be drawn.
    ///
    /// `on_failed` runs instead when the widget can't draw video at all, as
    /// without OpenGL.
    pub fn new(
        player: &'static Player,
        on_ready: impl Fn() + 'static,
        on_failed: impl Fn() + 'static,
    ) -> Self {
        let area = gtk::GLArea::builder()
            .auto_render(false)
            .hexpand(true)
            .vexpand(true)
            // The video takes the focus while it plays, so that a screen
            // reader names what is playing.
            .focusable(true)
            .accessible_role(gtk::AccessibleRole::Group)
            .css_classes(["video"])
            .build();
        let renderer: Rc<RefCell<Option<Renderer>>> = Rc::default();
        let failed: Rc<Cell<bool>> = Rc::default();
        let (frame_signal, frame_signalled) = async_channel::bounded(1);

        area.connect_realize({
            let renderer = Rc::clone(&renderer);
            let failed = Rc::clone(&failed);
            move |area| {
                area.make_current();
                let created = match area.error() {
                    Some(error) => Err(error.into()),
                    None => Renderer::new(player, frame_signal.clone()),
                };
                match created {
                    Ok(created) => {
                        *renderer.borrow_mut() = Some(created);
                        failed.set(false);
                        on_ready();
                    }
                    Err(error) => {
                        log::error!("cannot render video: {error:#}");
                        failed.set(true);
                        on_failed();
                    }
                }
            }
        });

        area.connect_unrealize({
            let renderer = Rc::clone(&renderer);
            move |area| {
                area.make_current();
                renderer.borrow_mut().take();
            }
        });

        area.connect_render({
            let renderer = Rc::clone(&renderer);
            move |_, _| {
                if let Some(renderer) = renderer.borrow().as_ref()
                    && let Err(error) = renderer.draw()
                {
                    log::error!("cannot draw video frame: {error}");
                }
                glib::Propagation::Stop
            }
        });

        let area_ref = area.downgrade();
        let frame_renderer = Rc::clone(&renderer);
        glib::spawn_future_local(async move {
            while frame_signalled.recv().await.is_ok() {
                let Some(area) = area_ref.upgrade() else {
                    break;
                };
                if frame_renderer
                    .borrow()
                    .as_ref()
                    .is_some_and(Renderer::has_new_frame)
                {
                    area.queue_render();
                }
            }
        });

        Self {
            area,
            renderer,
            failed,
        }
    }

    pub fn widget(&self) -> &gtk::GLArea {
        &self.area
    }

    /// Whether mpv can draw into the widget now: media loaded before then
    /// plays without video.
    pub fn is_ready(&self) -> bool {
        self.renderer.borrow().is_some()
    }

    /// Whether the last attempt to set up video drawing failed.
    pub fn has_failed(&self) -> bool {
        self.failed.get()
    }
}

struct Renderer {
    context: RenderContext<'static>,
    gl: Arc<GlLoader>,
}

impl Renderer {
    /// Must be called with the widget's GL context current.
    fn new(player: &'static Player, frame_signal: async_channel::Sender<()>) -> Result<Self> {
        let gl = Arc::new(GlLoader::load()?);
        let mut context = player
            .mpv()
            .create_render_context([
                RenderParam::ApiType(RenderParamApiType::OpenGl),
                RenderParam::InitParams(OpenGLInitParams {
                    get_proc_address: mpv_proc_address,
                    ctx: Arc::clone(&gl),
                }),
            ])
            .context("libmpv refused the GTK OpenGL context")?;
        context.set_update_callback(move || {
            // A full channel already holds a signal, and one signal is enough to
            // check for the latest frame.
            let _ = frame_signal.try_send(());
        });
        Ok(Self { context, gl })
    }

    fn has_new_frame(&self) -> bool {
        self.context
            .update()
            .is_ok_and(|flags| flags & mpv_render_update::Frame != 0)
    }

    /// Must be called from the widget's render handler, where GTK has made the
    /// GL context current and bound its framebuffer.
    fn draw(&self) -> libmpv2::Result<()> {
        let (width, height) = self.gl.viewport_size();
        self.context
            .render::<Arc<GlLoader>>(self.gl.draw_framebuffer(), width, height, true)
    }
}

fn mpv_proc_address(gl: &Arc<GlLoader>, name: &str) -> *mut c_void {
    gl.proc_address(name)
}
