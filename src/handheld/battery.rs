// The device's battery, from Linux's sysfs.
use crate::view::{GREY, MINT};
use egui::*;
use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub const REFRESH: Duration = Duration::from_secs(30);
const LOW: Color32 = Color32::from_rgb(255, 122, 110);
pub const SIZE: Vec2 = vec2(46., 26.);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reading {
    pub percent: u8,
    // On external power, whether still charging or full.
    pub charging: bool,
}

#[derive(Default)]
pub struct Battery {
    // None on a device without a battery.
    dir: Option<PathBuf>,
    last: Option<(Instant, Option<Reading>)>,
}

impl Battery {
    pub fn find(supplies: &Path) -> Self {
        let entries = std::fs::read_dir(supplies).into_iter().flatten().flatten();
        let mut dirs: Vec<_> = entries.map(|entry| entry.path()).collect();
        dirs.sort();
        let dir = dirs.into_iter().find(|dir| {
            // The scope "Device" is for the battery of a mouse or controller.
            field(dir, "type").as_deref() == Some("Battery")
                && field(dir, "scope").as_deref() != Some("Device")
                && read(dir).is_some()
        });
        Self { dir, last: None }
    }

    pub fn reading(&mut self) -> Option<Reading> {
        let dir = self.dir.as_deref()?;
        match self.last {
            Some((at, reading)) if at.elapsed() < REFRESH => reading,
            _ => {
                let reading = read(dir);
                self.last = Some((Instant::now(), reading));
                reading
            }
        }
    }
}

fn field(dir: &Path, name: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(name)).ok()?;
    Some(text.trim().to_owned())
}

fn read(dir: &Path) -> Option<Reading> {
    let percent: u8 = field(dir, "capacity")?.parse().ok()?;
    let status = field(dir, "status").unwrap_or_default();
    Some(Reading {
        percent: percent.min(100),
        charging: matches!(status.as_str(), "Charging" | "Full"),
    })
}

pub fn draw(p: &Painter, r: Rect, reading: Reading) {
    let color = if reading.charging {
        MINT
    } else if reading.percent <= 15 {
        LOW
    } else {
        GREY
    };
    let body = r.with_max_x(r.right() - 4.);
    p.rect_stroke(body, 5., Stroke::new(2., color), StrokeKind::Inside);
    let nub = Rect::from_center_size(r.right_center() - vec2(2., 0.), vec2(4., 10.));
    p.rect_filled(nub, 1., color);
    let inner = body.shrink(4.);
    let width = (inner.width() * f32::from(reading.percent) / 100.).max(2.);
    p.rect_filled(inner.with_max_x(inner.left() + width), 2., color);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_device_battery_and_not_a_controllers() {
        let root =
            std::env::temp_dir().join(format!("songpractice-battery-{}", std::process::id()));
        for (name, field, value) in [
            ("a-controller", "type", "Battery"),
            ("a-controller", "scope", "Device"),
            ("a-controller", "capacity", "50"),
            ("battery", "type", "Battery"),
            ("battery", "capacity", "92"),
            ("battery", "status", "Discharging"),
            ("charger", "type", "USB"),
        ] {
            std::fs::create_dir_all(root.join(name)).unwrap();
            std::fs::write(root.join(name).join(field), format!("{value}\n")).unwrap();
        }
        let expected = Reading {
            percent: 92,
            charging: false,
        };
        assert_eq!(Battery::find(&root).reading(), Some(expected));
        std::fs::write(root.join("battery/status"), "Full\n").unwrap();
        assert!(Battery::find(&root).reading().unwrap().charging);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(Battery::find(&root).reading(), None);
    }
}
