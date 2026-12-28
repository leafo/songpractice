// The windows for handhelds without X11 or Wayland. The firmware's SDL2 opens the screens
// and reads the touchscreen and buttons, and egui draws with OpenGL ES.
use crate::{
    handheld::{Handheld, Press},
    library, view,
};
use anyhow::{Result, anyhow};
use egui::{Context, Event, Modifiers, PointerButton, Pos2, Rect, TouchPhase, Vec2, pos2, vec2};
use sdl2::{
    VideoSubsystem,
    controller::{Axis, Button},
    event::Event as Sdl,
    mouse::MouseButton,
    video::{GLContext, Window},
};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

// How often to look for input while nothing moves on screen.
const POLL: Duration = Duration::from_millis(16);
// The same while the screens are off.
const RESTING_POLL: Duration = Duration::from_millis(100);
// How often to follow the sound while the screens don't move.
const FOLLOW: Duration = Duration::from_millis(50);
// SDL replaces a window's surface at its first swap and loses that frame.
const FIRST_FRAMES: u8 = 3;

fn sdl_error(e: String) -> anyhow::Error {
    anyhow!(e)
}

struct Screen {
    window: Window,
    ctx: Context,
    painter: Option<egui_glow::Painter>,
    // Frames to draw whether or not the interface asks.
    owed: u8,
    due: Instant,
    // The time the last frame took without waiting for the screen, in seconds.
    work: Option<f32>,
    // A PPM file to write whenever it doesn't exist. Deleting it takes another.
    screenshot: Option<PathBuf>,
}

impl Screen {
    fn open(video: &VideoSubsystem, display: Option<i32>) -> Result<Self> {
        let mut builder = video.window("Song Practice", 1024, 768);
        builder.opengl();
        if let Some(display) = display {
            let bounds = video.display_bounds(display).map_err(sdl_error)?;
            builder
                .position(bounds.x(), bounds.y())
                .fullscreen_desktop();
        }
        let ctx = Context::default();
        view::setup(&ctx);
        // Mesa 25.0 on the Mali-G52 is slow with the small triangles of smoothed edges.
        ctx.tessellation_options_mut(|o| o.feathering = false);
        Ok(Self {
            window: builder.build()?,
            ctx,
            painter: None,
            owed: FIRST_FRAMES,
            due: Instant::now(),
            work: None,
            screenshot: None,
        })
    }

    fn pixels(&self) -> Vec2 {
        let (w, h) = self.window.drawable_size();
        vec2(w as f32, h as f32)
    }

    fn blacken(&mut self, gl: &GLContext) -> Result<()> {
        self.window.gl_make_current(gl).map_err(sdl_error)?;
        if let Some(painter) = &mut self.painter {
            let (w, h) = self.window.drawable_size();
            painter.clear([w, h], [0., 0., 0., 1.]);
            self.window.gl_swap_window();
        }
        // For the first frame after this one.
        self.owed = FIRST_FRAMES;
        Ok(())
    }

    fn wants_drawing(&self) -> bool {
        self.owed > 0 || self.due <= Instant::now()
    }

    fn draw(
        &mut self,
        gl: &GLContext,
        time: f64,
        events: Vec<Event>,
        show: impl FnMut(&mut egui::Ui),
    ) -> Result<()> {
        self.window.gl_make_current(gl).map_err(sdl_error)?;
        let Some(painter) = &mut self.painter else {
            return Ok(());
        };
        let frame = Instant::now();
        self.owed = self.owed.saturating_sub(1);
        let (w, h) = self.window.drawable_size();
        let size = vec2(w as f32, h as f32) / self.ctx.pixels_per_point();
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            max_texture_side: Some(painter.max_texture_side()),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = self.ctx.run_ui(input, show);
        let delay = output
            .viewport_output
            .get(&egui::ViewportId::ROOT)
            .map_or(Duration::ZERO, |v| v.repaint_delay);
        let primitives = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        painter.clear([w, h], [0., 0., 0., 1.]);
        painter.paint_and_update_textures(
            [w, h],
            output.pixels_per_point,
            &primitives,
            &mut output.textures_delta,
        );
        self.work = Some(frame.elapsed().as_secs_f32());
        if let Some(path) = &self.screenshot
            && !path.exists()
            && let Err(e) = save_screen(painter, w, h, path)
        {
            eprintln!("Could not save {}: {e}", path.display());
            self.screenshot = None;
        }
        self.window.gl_swap_window();
        // egui asks for a repaint "never" as a very long delay.
        self.due = Instant::now() + delay.min(Duration::from_secs(3600));
        Ok(())
    }
}

// The power switches of the screens' backlights.
struct Backlights(Vec<PathBuf>);

impl Backlights {
    const ON: &str = "0";
    const OFF: &str = "4";

    fn find(folder: &Path) -> Self {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        Self(entries.map(|e| e.path().join("bl_power")).collect())
    }

    fn switch(&self, power: &str) {
        for path in &self.0 {
            if let Err(e) = std::fs::write(path, power) {
                eprintln!("Could not switch {}: {e}", path.display());
            }
        }
    }

    // The system lights the screens after the lid was closed.
    fn any_on(&self) -> bool {
        let on = |path| std::fs::read_to_string(path).is_ok_and(|s| s.trim() == Self::ON);
        self.0.iter().any(on)
    }
}

pub fn run(open: impl FnOnce(&Context) -> library::Window) -> Result<()> {
    // Touches arrive as touches, and not a second time as a mouse.
    sdl2::hint::set("SDL_TOUCH_MOUSE_EVENTS", "0");
    let sdl = sdl2::init().map_err(sdl_error)?;
    let video = sdl.video().map_err(sdl_error)?;
    let attr = video.gl_attr();
    attr.set_context_profile(sdl2::video::GLProfile::GLES);
    attr.set_context_version(2, 0);
    attr.set_double_buffer(true);
    attr.set_depth_size(0);
    // With two screens, the second one is the touchscreen.
    let displays = if video.current_video_driver() == "KMSDRM" {
        video.num_video_displays().map_err(sdl_error)?
    } else {
        0
    };
    let (mut touchscreen, mut top) = match displays {
        0 => (Screen::open(&video, None)?, None),
        1 => (Screen::open(&video, Some(0))?, None),
        _ => {
            let top = Screen::open(&video, Some(0))?;
            (Screen::open(&video, Some(1))?, Some(top))
        }
    };
    let gl = touchscreen.window.gl_create_context().map_err(sdl_error)?;
    if let Err(e) = video.gl_set_swap_interval(1) {
        eprintln!("No vertical sync: {e}");
    }
    // SDL owns the current context for the lifetime of the painters.
    let glow = Arc::new(unsafe {
        egui_glow::glow::Context::from_loader_function(|s| video.gl_get_proc_address(s).cast())
    });
    for screen in [Some(&mut touchscreen), top.as_mut()].into_iter().flatten() {
        let painter = egui_glow::Painter::new(glow.clone(), "", None, false);
        screen.painter = Some(painter.map_err(|e| anyhow!("{e}"))?);
    }
    if let Some(path) = std::env::var_os("SONGPRACTICE_SCREENSHOT").map(PathBuf::from) {
        if let Some(top) = &mut top {
            top.screenshot = Some(path.with_extension("top.ppm"));
        }
        touchscreen.screenshot = Some(path);
    }

    let mut app = Handheld::new(open(top.as_ref().map_or(&touchscreen.ctx, |top| &top.ctx)));
    let controllers = sdl.game_controller().map_err(sdl_error)?;
    let mut opened = Vec::new();
    let mut pump = sdl.event_pump().map_err(sdl_error)?;
    let mut pointer = Pointer::default();
    let mut pad = Pad::default();
    let backlights = Backlights::find("/sys/class/backlight".as_ref());
    let mut rest_in = Duration::MAX;
    let started = Instant::now();
    'frames: loop {
        let pixels = touchscreen.pixels();
        let mut events = Vec::new();
        let mut presses = Vec::new();
        let mut due = touchscreen.due;
        if let Some(top) = &top {
            due = due.min(top.due);
            if app.playing() {
                due = due.min(Instant::now() + FOLLOW);
            }
            if touchscreen.owed + top.owed > 0 {
                due = Instant::now();
            }
            if app.resting() {
                due = Instant::now() + Duration::from_secs(1);
            } else if let Some(rest) = Instant::now().checked_add(rest_in) {
                due = due.min(rest);
            }
        }
        let poll = if app.resting() { RESTING_POLL } else { POLL };
        loop {
            for event in pump.poll_iter() {
                match event {
                    Sdl::Quit { .. } => break 'frames,
                    Sdl::ControllerDeviceAdded { which, .. } => match controllers.open(which) {
                        Ok(controller) => opened.push(controller),
                        Err(e) => eprintln!("Could not open the gamepad: {e}"),
                    },
                    _ => {}
                }
                presses.extend(pad.translate(&event, Instant::now()));
                pointer.translate(event, pixels, &mut events);
            }
            let now = Instant::now();
            presses.extend(pad.repeat(now));
            if !events.is_empty() || !presses.is_empty() || now >= due {
                break;
            }
            std::thread::sleep(poll.min(due - now));
        }
        let time = started.elapsed().as_secs_f64();
        let scale = touchscreen.ctx.pixels_per_point();
        for event in &mut events {
            if let Event::PointerMoved(pos)
            | Event::PointerButton { pos, .. }
            | Event::Touch { pos, .. } = event
            {
                *pos = (pos.to_vec2() / scale).to_pos2();
            }
        }
        let Some(top) = &mut top else {
            let work = touchscreen.work;
            touchscreen.draw(&gl, time, events, |ui| app.window.show(ui, work))?;
            continue;
        };
        let input = !events.is_empty() || !presses.is_empty();
        if app.resting() {
            if !input && !backlights.any_on() {
                continue;
            }
            app.wake(Instant::now());
            backlights.switch(Backlights::ON);
            // The input that wakes the screens does nothing else.
            pad.held = None;
            events.clear();
            presses.clear();
        }
        for press in presses {
            app.press(press, &touchscreen.ctx);
        }
        app.update(&top.ctx, top.work, pointer.finger.is_some());
        if app.bottom_changed() || input || touchscreen.wants_drawing() {
            touchscreen.draw(&gl, time, events, |ui| app.bottom(ui))?;
        }
        if app.quit {
            break;
        }
        rest_in = app.rest_in(input, Instant::now());
        if rest_in.is_zero() {
            app.rest();
            touchscreen.blacken(&gl)?;
            top.blacken(&gl)?;
            backlights.switch(Backlights::OFF);
            continue;
        }
        if input || top.wants_drawing() {
            top.draw(&gl, time, vec![], |ui| app.top(ui))?;
        }
    }
    if app.resting() {
        backlights.switch(Backlights::ON);
    }
    app.window.close();
    for screen in [Some(&mut touchscreen), top.as_mut()].into_iter().flatten() {
        if let Some(painter) = &mut screen.painter {
            painter.destroy();
        }
    }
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

// Turns the gamepad into presses. Directions repeat while they are held.
#[derive(Default)]
struct Pad {
    // The triggers and the directions of the stick that are past their threshold.
    axes: Vec<Press>,
    held: Option<(Press, Instant)>,
}

impl Pad {
    const DELAY: Duration = Duration::from_millis(400);
    const EVERY: Duration = Duration::from_millis(120);

    fn translate(&mut self, event: &Sdl, now: Instant) -> Vec<Press> {
        let press = match event {
            Sdl::ControllerButtonDown { button, .. } => button_press(*button),
            Sdl::ControllerButtonUp { button, .. } => {
                if let Some(press) = button_press(*button) {
                    self.release(press);
                }
                None
            }
            Sdl::ControllerAxisMotion { axis, value, .. } => {
                return self.axis(*axis, f32::from(*value) / f32::from(i16::MAX), now);
            }
            Sdl::ControllerDeviceRemoved { .. } => {
                *self = Self::default();
                None
            }
            _ => None,
        };
        press
            .map(|press| self.press(press, now))
            .into_iter()
            .collect()
    }

    fn press(&mut self, press: Press, now: Instant) -> Press {
        use Press::*;
        let repeats = matches!(
            press,
            Up | Down | Left | Right | StickUp | StickDown | StickLeft | StickRight
        );
        self.held = repeats.then_some((press, now + Self::DELAY));
        press
    }

    fn release(&mut self, press: Press) {
        self.held = self.held.filter(|held| held.0 != press);
    }

    fn axis(&mut self, axis: Axis, value: f32, now: Instant) -> Vec<Press> {
        let sides: &[_] = match axis {
            Axis::LeftX => &[(Press::StickLeft, -value), (Press::StickRight, value)],
            Axis::LeftY => &[(Press::StickUp, -value), (Press::StickDown, value)],
            Axis::TriggerLeft => &[(Press::L2, value)],
            Axis::TriggerRight => &[(Press::R2, value)],
            _ => return vec![],
        };
        let mut presses = Vec::new();
        for &(press, value) in sides {
            let on = self.axes.contains(&press);
            // A lower threshold for the release keeps a trembling stick from repeating.
            if !on && value > 0.65 {
                self.axes.push(press);
                presses.push(self.press(press, now));
            } else if on && value < 0.4 {
                self.axes.retain(|&other| other != press);
                self.release(press);
            }
        }
        presses
    }

    fn repeat(&mut self, now: Instant) -> Option<Press> {
        let (press, at) = self.held.as_mut()?;
        if now < *at {
            return None;
        }
        *at = now + Self::EVERY;
        Some(*press)
    }
}

fn button_press(button: Button) -> Option<Press> {
    Some(match button {
        Button::A => Press::A,
        Button::B => Press::B,
        Button::X => Press::X,
        Button::Y => Press::Y,
        Button::DPadUp => Press::Up,
        Button::DPadDown => Press::Down,
        Button::DPadLeft => Press::Left,
        Button::DPadRight => Press::Right,
        Button::LeftShoulder => Press::L1,
        Button::RightShoulder => Press::R1,
        Button::Start => Press::Start,
        Button::Back => Press::Select,
        _ => return None,
    })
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
    fn backlights_switch_together() {
        let folder =
            std::env::temp_dir().join(format!("songpractice-lights-{}", std::process::id()));
        for name in ["backlight0", "backlight1"] {
            std::fs::create_dir_all(folder.join(name)).unwrap();
            std::fs::write(folder.join(name).join("bl_power"), "0\n").unwrap();
        }
        let backlights = Backlights::find(&folder);
        assert!(backlights.any_on());
        backlights.switch(Backlights::OFF);
        assert!(!backlights.any_on());
        std::fs::write(folder.join("backlight1/bl_power"), "0\n").unwrap();
        assert!(backlights.any_on());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn stick_and_dpad_repeat_until_released() {
        let mut pad = Pad::default();
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(pad.axis(Axis::LeftY, -0.9, at(0)), [Press::StickUp]);
        assert!(pad.axis(Axis::LeftY, -0.5, at(10)).is_empty());
        assert_eq!(pad.repeat(at(300)), None);
        assert_eq!(pad.repeat(at(400)), Some(Press::StickUp));
        assert_eq!(pad.repeat(at(450)), None);
        assert_eq!(pad.repeat(at(520)), Some(Press::StickUp));
        assert!(pad.axis(Axis::LeftY, 0., at(530)).is_empty());
        assert_eq!(pad.repeat(at(900)), None);
        assert_eq!(pad.axis(Axis::TriggerLeft, 1., at(900)), [Press::L2]);
        assert_eq!(pad.repeat(at(2000)), None);
    }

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
