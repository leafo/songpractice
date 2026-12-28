// The window for handhelds without X11 or Wayland. The firmware's SDL2 opens the screen
// and reads the touchscreen, and egui draws with OpenGL ES.
use crate::{library, view};
use anyhow::{Result, anyhow};
use egui::{Context, Event, Modifiers, PointerButton, Pos2, Rect, TouchPhase, Vec2, pos2, vec2};
use sdl2::{event::Event as Sdl, mouse::MouseButton};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

// How often to look for input while nothing moves on screen.
const POLL: Duration = Duration::from_millis(16);

pub fn run(open: impl FnOnce(&Context) -> library::Window) -> Result<()> {
    let error = |e: String| anyhow!(e);
    // Touches arrive as touches, and not a second time as a mouse.
    sdl2::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");
    let sdl = sdl2::init().map_err(error)?;
    let video = sdl.video().map_err(error)?;
    let attr = video.gl_attr();
    attr.set_context_profile(sdl2::video::GLProfile::GLES);
    attr.set_context_version(2, 0);
    attr.set_double_buffer(true);
    attr.set_depth_size(0);
    let mut builder = video.window("Song Practice", 1024, 768);
    builder.opengl();
    // With two screens, the second one is the touchscreen.
    if video.current_video_driver() == "KMSDRM" {
        if video.num_video_displays().map_err(error)? > 1 {
            let bounds = video.display_bounds(1).map_err(error)?;
            builder.position(bounds.x(), bounds.y());
        }
        builder.fullscreen_desktop();
    }
    let window = builder.build()?;
    let _gl_context = window.gl_create_context().map_err(error)?;
    if let Err(e) = video.gl_set_swap_interval(1) {
        eprintln!("No vertical sync: {e}");
    }
    // SDL owns the current context for the lifetime of the painter.
    let gl = Arc::new(unsafe {
        egui_glow::glow::Context::from_loader_function(|s| video.gl_get_proc_address(s).cast())
    });
    let mut painter = egui_glow::Painter::new(gl, "", None, false).map_err(|e| anyhow!("{e}"))?;
    let ctx = Context::default();
    view::setup(&ctx);
    // Mesa 25.0 on the Mali-G52 is slow with the small triangles of smoothed edges.
    ctx.tessellation_options_mut(|o| o.feathering = false);
    let mut app = open(&ctx);
    let mut pump = sdl.event_pump().map_err(error)?;
    let mut pointer = Pointer::default();
    // A PPM file to write whenever it doesn't exist. Deleting it takes another.
    let mut screenshot = std::env::var_os("SONGPRACTICE_SCREENSHOT").map(PathBuf::from);
    let started = Instant::now();
    let mut due = started;
    let mut work = None;
    'frames: loop {
        let (w, h) = window.drawable_size();
        let pixels = vec2(w as f32, h as f32);
        let mut events = Vec::new();
        loop {
            for event in pump.poll_iter() {
                if matches!(event, Sdl::Quit { .. }) {
                    break 'frames;
                }
                pointer.translate(event, pixels, &mut events);
            }
            let now = Instant::now();
            if !events.is_empty() || now >= due {
                break;
            }
            std::thread::sleep(POLL.min(due - now));
        }
        let frame = Instant::now();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, pixels)),
            max_texture_side: Some(painter.max_texture_side()),
            time: Some(started.elapsed().as_secs_f64()),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, |ui| app.show(ui, work));
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::ZERO, |v| v.repaint_delay);
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        painter.clear([w, h], [0., 0., 0., 1.]);
        painter.paint_and_update_textures(
            [w, h],
            output.pixels_per_point,
            &primitives,
            &mut output.textures_delta,
        );
        work = Some(frame.elapsed().as_secs_f32());
        if let Some(path) = &screenshot
            && !path.exists()
            && let Err(e) = save_screen(&painter, w, h, path)
        {
            eprintln!("Could not save {}: {e}", path.display());
            screenshot = None;
        }
        window.gl_swap_window();
        // egui asks for a repaint "never" as a very long delay.
        due = Instant::now() + delay.min(Duration::from_secs(3600));
    }
    app.close();
    painter.destroy();
    Ok(())
}

fn save_screen(painter: &egui_glow::Painter, w: u32, h: u32, path: &Path) -> std::io::Result<()> {
    let image = painter.read_screen_rgba([w, h]);
    let mut out = format!("P6 {w} {h} 255\n").into_bytes();
    out.extend(image.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]));
    let partial = path.with_extension("part");
    std::fs::write(&partial, out)?;
    std::fs::rename(partial, path)
}

// Turns touches and the mouse into egui events. The first finger down is the pointer.
#[derive(Default)]
struct Pointer {
    finger: Option<i64>,
}

impl Pointer {
    fn translate(&mut self, event: Sdl, screen: Vec2, out: &mut Vec<Event>) {
        let button = |pos, button, pressed| Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let (phase, device, id, x, y) = match event {
            Sdl::FingerDown {
                touch_id,
                finger_id,
                x,
                y,
                ..
            } => (TouchPhase::Start, touch_id, finger_id, x, y),
            Sdl::FingerMotion {
                touch_id,
                finger_id,
                x,
                y,
                ..
            } => (TouchPhase::Move, touch_id, finger_id, x, y),
            Sdl::FingerUp {
                touch_id,
                finger_id,
                x,
                y,
                ..
            } => (TouchPhase::End, touch_id, finger_id, x, y),
            Sdl::MouseMotion { x, y, .. } => {
                return out.push(Event::PointerMoved(pos2(x as f32, y as f32)));
            }
            Sdl::MouseButtonDown {
                mouse_btn, x, y, ..
            }
            | Sdl::MouseButtonUp {
                mouse_btn, x, y, ..
            } => {
                let which = match mouse_btn {
                    MouseButton::Left => PointerButton::Primary,
                    MouseButton::Right => PointerButton::Secondary,
                    _ => return,
                };
                let pressed = matches!(event, Sdl::MouseButtonDown { .. });
                return out.push(button(pos2(x as f32, y as f32), which, pressed));
            }
            _ => return,
        };
        let pos = pos2(x * screen.x, y * screen.y);
        out.push(Event::Touch {
            device_id: egui::TouchDeviceId(device as u64),
            id: egui::TouchId(id as u64),
            phase,
            pos,
            force: None,
        });
        match phase {
            TouchPhase::Start if self.finger.is_none() => {
                self.finger = Some(id);
                out.push(Event::PointerMoved(pos));
                out.push(button(pos, PointerButton::Primary, true));
            }
            TouchPhase::Move if self.finger == Some(id) => out.push(Event::PointerMoved(pos)),
            TouchPhase::End if self.finger == Some(id) => {
                self.finger = None;
                out.push(button(pos, PointerButton::Primary, false));
                out.push(Event::PointerGone);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_first_finger_moves_the_pointer() {
        let mut pointer = Pointer::default();
        let mut touch = |id, x, down| {
            let (timestamp, touch_id, finger_id) = (0, 1, id);
            let (y, dx, dy, pressure) = (0.5, 0., 0., 1.);
            let event = if down {
                Sdl::FingerDown {
                    timestamp,
                    touch_id,
                    finger_id,
                    x,
                    y,
                    dx,
                    dy,
                    pressure,
                }
            } else {
                Sdl::FingerUp {
                    timestamp,
                    touch_id,
                    finger_id,
                    x,
                    y,
                    dx,
                    dy,
                    pressure,
                }
            };
            let mut out = Vec::new();
            pointer.translate(event, vec2(1024., 768.), &mut out);
            out
        };
        let first = touch(1, 0.25, true);
        assert_eq!(first[1], Event::PointerMoved(pos2(256., 384.)));
        assert_eq!(first.len(), 3);
        assert_eq!(touch(2, 0.75, true).len(), 1);
        assert_eq!(touch(2, 0.75, false).len(), 1);
        assert_eq!(touch(1, 0.25, false).last(), Some(&Event::PointerGone));
    }
}
