// The options pages. Touches and buttons change a row in the same way.
use super::controls::*;
use crate::{
    App,
    guitar::{Guitar, MAX_CAPO, key_choices},
    mixer::Channel,
    settings::MAX_AUDIO_DELAY,
    view::{GREY, GRID, MINT, WHITE},
};
use egui::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tab {
    Sound,
    Key,
    View,
    Delay,
}

const TABS: [(Tab, &str); 4] = [
    (Tab::Sound, "Sound"),
    (Tab::Key, "Key"),
    (Tab::View, "View"),
    (Tab::Delay, "Audio delay"),
];

impl Tab {
    pub fn beside(self, next: bool) -> Self {
        let i = TABS.iter().position(|t| t.0 == self).unwrap();
        TABS[(i + if next { 1 } else { TABS.len() - 1 }) % TABS.len()].0
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    Press,
    Less,
    More,
    Pick(usize),
    Volume(u8),
}

pub enum Row {
    Choice([(&'static str, bool); 2]),
    Level(&'static str, Channel),
    Toggle(&'static str, bool),
    Step(String, String),
    Action(&'static str),
    // The key of the chart. The grid of keys is below it.
    // The original key, and the semitones from it.
    Keys(String, i8),
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Self::Keys(..) => 376.,
            Self::Step(..) => 112.,
            _ => 94.,
        }
    }
}

// The channels in the order of their rows, after the choice of source.
fn channels(app: &mut App) -> Vec<(&'static str, &mut Channel)> {
    let instrumentals = !app.songs[app.index].instrumentals.is_empty();
    let mix = &mut app.mix;
    let mut channels = vec![
        ("Recording", &mut mix.recording),
        ("Synth chords", &mut mix.chords),
        ("Vocal melody", &mut mix.melody),
    ];
    if instrumentals || mix.instrumental.enabled {
        channels.push(("Instrumental", &mut mix.instrumental));
    }
    channels.extend([
        ("Metronome", &mut mix.metronome),
        ("Count-in", &mut mix.count),
        ("Master", &mut mix.master),
    ]);
    channels
}

fn aids(app: &mut App) -> [(&'static str, &mut bool); 5] {
    let aids = &mut app.aids;
    [
        ("Visual metronome", &mut aids.visual_metronome),
        ("Hide vocal melody, timed lyrics", &mut aids.hide_vocal_cues),
        ("Hide all lyrics", &mut aids.hide_lyrics),
        ("Hide next chord", &mut aids.hide_next_chord),
        ("Hide all chords", &mut aids.hide_chords),
    ]
}

pub fn rows(app: &mut App, tab: Tab) -> Vec<Row> {
    let song = app.songs[app.index].clone();
    match tab {
        Tab::Sound => {
            let source = app.mix.source_name(!song.instrumentals.is_empty());
            let choices = ["Recording only", "Synth only"].map(|name| (name, name == source));
            let levels = channels(app)
                .into_iter()
                .map(|(name, channel)| Row::Level(name, *channel));
            [Row::Choice(choices)].into_iter().chain(levels).collect()
        }
        Tab::Key => {
            let guitar = &app.guitars[app.index];
            let capo = match guitar.capo {
                0 => "No capo".into(),
                capo => format!("Capo {capo}"),
            };
            vec![
                Row::Keys(song.key.clone(), app.guitars[app.index].semitones),
                Row::Step(capo, format!("{} shapes", guitar.shape_key)),
                Row::Action("Reset"),
            ]
        }
        Tab::View => {
            let zoom = Row::Step(format!("{:.0}%", app.zoom * 100.), "Timeline zoom".into());
            let toggles = aids(app).map(|(name, on)| Row::Toggle(name, *on));
            [zoom].into_iter().chain(toggles).collect()
        }
        Tab::Delay => vec![
            Row::Step(
                format!("{} ms", app.settings.current.audio_delay),
                "Audio delay".into(),
            ),
            Row::Action("Calibrate"),
            Row::Action("Reset to 0ms"),
        ],
    }
}

fn step(value: usize, change: Change, by: usize, range: std::ops::RangeInclusive<usize>) -> usize {
    match change {
        Change::Less => value.saturating_sub(by).max(*range.start()),
        Change::More => (value + by).min(*range.end()),
        _ => value,
    }
}

pub fn change(app: &mut App, tab: Tab, row: usize, change: Change) {
    let song = app.songs[app.index].clone();
    match (tab, row) {
        (Tab::Sound, 0) => {
            let synth = match change {
                Change::Pick(i) => i == 1,
                Change::Press => app.mix.recording.enabled,
                change => change == Change::More,
            };
            app.mix
                .select_sources(synth, !song.instrumentals.is_empty());
        }
        (Tab::Sound, _) => {
            if let Some((_, channel)) = channels(app).into_iter().nth(row - 1) {
                match change {
                    Change::Press => {
                        channel.enabled = !channel.enabled;
                        return;
                    }
                    Change::Volume(volume) => channel.volume = volume,
                    _ => channel.volume = step(channel.volume.into(), change, 10, 0..=100) as u8,
                }
                channel.enabled |= channel.volume > 0;
            }
        }
        (Tab::Key, _) => {
            let guitar = &mut app.guitars[app.index];
            let (mut capo, mut semitones) = (guitar.capo, guitar.semitones);
            match (row, change) {
                (0, Change::Pick(i)) => semitones = key_choices(&song.key)[i].1,
                (1, change) => capo = step(capo, change, 1, 0..=MAX_CAPO),
                (2, Change::Press) => (capo, semitones) = (song.capo, 0),
                _ => {}
            }
            let pitch_changed = semitones != guitar.semitones;
            if pitch_changed || capo != guitar.capo {
                *guitar = Guitar::new(&song, capo, semitones);
            }
            if pitch_changed {
                app.restart_if_playing();
            }
        }
        (Tab::View, 0) => {
            let zoom = (app.zoom * 100.).round() as usize;
            app.zoom = step(zoom, change, 20, 80..=200) as f32 / 100.;
        }
        (Tab::View, _) => {
            if let Some((_, on)) = aids(app).into_iter().nth(row - 1) {
                *on = !*on;
            }
        }
        (Tab::Delay, 1) if change == Change::Press => app.start_calibration(),
        (Tab::Delay, _) => {
            let delay = &mut app.settings.current.audio_delay;
            match (row, change) {
                (0, change) => *delay = step(*delay, change, 5, 0..=MAX_AUDIO_DELAY),
                (2, Change::Press) => *delay = 0,
                _ => {}
            }
            app.audio.set_delay(*delay);
        }
    }
}

pub fn tabs(ui: &mut Ui, r: Rect, current: Tab) -> Option<Tab> {
    let mut chosen = None;
    for (i, (tab, name)) in TABS.into_iter().enumerate() {
        let r = Rect::from_min_size(r.min + vec2(0., i as f32 * 116.), vec2(r.width(), 104.));
        let on = tab == current;
        if button(ui, r, name, on_fill(on)).clicked() {
            chosen = Some(tab);
        }
        let middle = Align2::CENTER_CENTER;
        label(ui.painter(), r.center(), middle, name, 28., on_ink(on));
    }
    chosen
}

// `selected` is the row, and the key within the grid of keys.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    app: &mut App,
    tab: Tab,
    selected: (usize, usize),
    reveal: bool,
) -> Option<(usize, Change)> {
    let sounding = app.guitars[app.index].sounding_key.clone();
    let rows = rows(app, tab);
    let mut changed = None;
    scroll_rows(
        ui,
        area,
        TABS.iter().find(|t| t.0 == tab).unwrap().1,
        |ui| {
            for (i, row) in rows.iter().enumerate() {
                let selected = (i == selected.0).then_some(selected.1);
                let r = next_row(ui, row.height(), selected.is_some() && reveal);
                let change = ui
                    .push_id(i, |ui| row.show(ui, r, &sounding, selected))
                    .inner;
                changed = changed.or(change.map(|change| (i, change)));
            }
        },
    );
    changed
}

impl Row {
    fn show(
        &self,
        ui: &mut Ui,
        r: Rect,
        sounding: &str,
        selected: Option<usize>,
    ) -> Option<Change> {
        let mut change = None;
        let p = ui.painter().clone();
        let middle = Align2::CENTER_CENTER;
        let mut click = |res: Response, what| {
            if res.clicked() {
                change = Some(what);
            }
        };
        let mut focus = r;
        match self {
            Self::Choice(choices) => {
                for (i, (r, (name, on))) in
                    columns(r, [0., 0.]).into_iter().zip(choices).enumerate()
                {
                    click(button(ui, r, name, on_fill(*on)), Change::Pick(i));
                    label(&p, r.center(), middle, name, 28., on_ink(*on));
                }
            }
            Self::Level(name, channel) => {
                let [toggle, level] = columns_with_gap(r, 8., [0., 358.]);
                focus = toggle;
                click(on_off(ui, toggle, name, channel.enabled), Change::Press);
                let Stepper { less, more, value } = stepper(ui, level, 96.);
                click(less, Change::Less);
                click(more, Change::More);
                if let Some(volume) = slide(ui, value, channel.volume)
                    && volume != channel.volume
                {
                    change = Some(Change::Volume(volume));
                }
                let (ink, fill) = if channel.enabled {
                    (WHITE, MINT)
                } else {
                    (GREY, GREY)
                };
                let percent = format!("{}%", channel.volume);
                label(
                    &p,
                    value.center() - vec2(0., 12.),
                    middle,
                    &percent,
                    28.,
                    ink,
                );
                let track = Rect::from_center_size(value.center() + vec2(0., 20.), vec2(120., 8.));
                p.rect_filled(track, 4., GRID);
                let width = track.width() * f32::from(channel.volume) / 100.;
                p.rect_filled(track.with_max_x(track.left() + width), 4., fill);
            }
            Self::Toggle(name, on) => click(on_off(ui, r, name, *on), Change::Press),
            Self::Step(value, note) => {
                let step = stepper(ui, r, 112.);
                click(step.less, Change::Less);
                click(step.more, Change::More);
                let c = step.value.center();
                label(&p, c - vec2(0., 16.), middle, value, 36., WHITE);
                label(&p, c + vec2(0., 24.), middle, note, 24., MINT);
            }
            Self::Action(name) => {
                click(button(ui, r, "action", GRID), Change::Press);
                label(&p, r.center(), middle, name, 28., WHITE);
            }
            Self::Keys(chart, semitones) => {
                if *semitones != 0 {
                    let text = format!("Transpose {semitones:+}");
                    let right = r.right_top() + vec2(0., 20.);
                    label(&p, right, Align2::RIGHT_CENTER, &text, 24., WHITE);
                }
                let text = format!("Original key: {chart}");
                label(
                    &p,
                    r.min + vec2(0., 20.),
                    Align2::LEFT_CENTER,
                    &text,
                    24.,
                    GREY,
                );
                let grid = r.with_min_y(r.top() + 52.);
                let keys = key_choices(chart);
                for (y, line) in super::controls::rows(grid, [0.; 3]).into_iter().enumerate() {
                    for (x, r) in columns(line, [0.; 4]).into_iter().enumerate() {
                        let i = 4 * y + x;
                        let name = &keys[i].0;
                        let on = name == sounding;
                        click(button(ui, r, i, on_fill(on)), Change::Pick(i));
                        label(&p, r.center(), middle, name, 36., on_ink(on));
                        if selected == Some(i) {
                            focus = r;
                        }
                    }
                }
            }
        }
        if selected.is_some() {
            outline(&p, focus);
        }
        change
    }
}

fn on_off(ui: &mut Ui, r: Rect, name: &str, on: bool) -> Response {
    let res = button(ui, r, "toggle", on_fill(on));
    let p = ui.painter();
    let ink = on_ink(on);
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    let state = if on { "On" } else { "Off" };
    label(p, r.right_center() - vec2(22., 0.), right, state, 24., ink);
    let room = r.width() - 100.;
    fit(
        p,
        r.left_center() + vec2(22., 0.),
        left,
        name,
        28.,
        ink,
        room,
    );
    res
}
