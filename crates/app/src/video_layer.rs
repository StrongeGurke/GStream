//! Where Windows leaves a hole for the video's window, Android (and the Linux preview) draw the
//! picture into the interface: mpv renders into a framebuffer of its own, which is then copied to
//! its place. Everything painted after it, the controls, lies on top as usual.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};
use gstream_player::VideoOutput;

#[derive(Clone, Copy)]
struct Target {
    fbo: glow::Framebuffer,
    texture: glow::Texture,
    size: (i32, i32),
    /// Made just now, nothing drawn into it yet.
    empty: bool,
}

/// One picture on screen at a time, so one framebuffer, sized to it.
static TARGET: Mutex<Option<Target>> = Mutex::new(None);

/// The video in `rect`, as a shape of the interface.
pub fn shape(rect: Rect, video: VideoOutput) -> egui::Shape {
    let paint = egui_glow::CallbackFn::new(move |info, painter| {
        let gl = painter.gl();
        let place = info.viewport_in_pixels();
        let clip = info.clip_rect_in_pixels();
        let size = (place.width_px.max(1), place.height_px.max(1));
        let mut target = TARGET.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: called by egui on its GL thread; egui sets its own state again afterwards.
        unsafe {
            let Some(t) = ensure(gl, &mut target, size) else {
                return;
            };
            // Asked every time, so that mpv is told about each of its updates.
            let news = video.has_news() || t.empty;
            // mpv expects the state of a fresh context.
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(None);
            gl.bind_buffer(glow::ARRAY_BUFFER, None);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, None);
            gl.use_program(None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
            if news {
                if !video.render(t.fbo.0.get(), size.0, size.1) {
                    return;
                }
                if let Some(t) = target.as_mut() {
                    t.empty = false;
                }
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(t.fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, painter.intermediate_fbo());
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(
                clip.left_px,
                clip.from_bottom_px,
                clip.width_px,
                clip.height_px,
            );
            let (x, y) = (place.left_px, place.from_bottom_px);
            gl.blit_framebuffer(
                0,
                0,
                size.0,
                size.1,
                x,
                y,
                x + size.0,
                y + size.1,
                glow::COLOR_BUFFER_BIT,
                glow::NEAREST,
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
        }
    });
    egui::Shape::Callback(egui::PaintCallback {
        rect,
        callback: Arc::new(paint),
    })
}

/// # Safety
/// The GL context of `gl` must be current.
unsafe fn ensure(
    gl: &glow::Context,
    target: &mut Option<Target>,
    size: (i32, i32),
) -> Option<Target> {
    if let Some(t) = *target {
        // A new context after a restart of the window has none of the old objects.
        // SAFETY: by the caller.
        let alive = unsafe { gl.is_framebuffer(t.fbo) };
        if alive && t.size == size {
            return Some(t);
        }
        if alive {
            // SAFETY: by the caller.
            unsafe {
                gl.delete_framebuffer(t.fbo);
                gl.delete_texture(t.texture);
            }
        }
        *target = None;
    }
    // SAFETY: by the caller.
    unsafe {
        let texture = gl.create_texture().ok()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA8 as i32,
            size.0,
            size.1,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        let fbo = gl.create_framebuffer().ok()?;
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        gl.framebuffer_texture_2d(
            glow::FRAMEBUFFER,
            glow::COLOR_ATTACHMENT0,
            glow::TEXTURE_2D,
            Some(texture),
            0,
        );
        let t = Target {
            fbo,
            texture,
            size,
            empty: true,
        };
        *target = Some(t);
        Some(t)
    }
}
