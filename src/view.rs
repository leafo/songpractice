use crate::{
    audio::Clock,
    song::{Line, Song},
};
use egui::{self, *};
pub const BG: Color32 = Color32::from_rgb(16, 25, 37);
pub const MINT: Color32 = Color32::from_rgb(112, 226, 199);
pub const GOLD: Color32 = Color32::from_rgb(255, 202, 112);
pub const WHITE: Color32 = Color32::from_rgb(247, 245, 237);
pub const GREY: Color32 = Color32::from_rgb(168, 186, 201);
pub const PANEL: Color32 = Color32::from_rgb(25, 40, 57);
pub const GRID: Color32 = Color32::from_rgb(46, 64, 83);
const BLUE: Color32 = Color32::from_rgb(136, 183, 238);
const LAVENDER: Color32 = Color32::from_rgb(196, 161, 255);
const HEAD: f32 = 360.;
const BEAT_WIDTH: f32 = 76.;
pub fn setup(ctx: &Context) {
    ctx.all_styles_mut(|s| {
        s.visuals.widgets.inactive.bg_fill = GRID;
        s.visuals.widgets.inactive.weak_bg_fill = GRID;
        s.visuals.widgets.inactive.fg_stroke.color = WHITE;
        s.visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(50, 82, 98);
        s.visuals.selection.bg_fill = Color32::from_rgb(31, 88, 83);
        s.visuals.extreme_bg_color = BG;
        s.visuals.panel_fill = PANEL;
        s.visuals.window_fill = PANEL;
        s.visuals.override_text_color = None;
        for font in s.text_styles.values_mut() {
            font.size = font.size.max(14.);
        }
    });
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "Lato".into(),
        FontData::from_static(include_bytes!("../assets/fonts/Lato-Bold.ttf")).into(),
    );
    fonts
        .families
        .get_mut(&FontFamily::Proportional)
        .unwrap()
        .insert(0, "Lato".into());
    ctx.set_fonts(fonts);
}
struct Canvas {
    p: Painter,
    area: Rect,
    x: f32,
    y: f32,
    k: f32,
}
impl Canvas {
    fn pt(&self, x: f32, y: f32) -> Pos2 {
        self.area.min + vec2(x * self.x, y * self.y)
    }
    fn rect(&self, x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(self.pt(x, y), vec2(w * self.x, h * self.y))
    }
    fn fill(&self, r: Rect, round: f32, c: Color32) {
        self.p.rect_filled(r, round * self.k, c);
    }
    fn line(&self, a: (f32, f32), b: (f32, f32), w: f32, c: Color32) {
        self.p.line_segment(
            [self.pt(a.0, a.1), self.pt(b.0, b.1)],
            Stroke::new((self.k * w).max(0.7), c),
        );
    }
    fn txt(&self, x: f32, y: f32, a: Align2, t: &str, size: f32, c: Color32) {
        self.p
            .text(self.pt(x, y), a, t, FontId::proportional(size * self.k), c);
    }
    fn loop_boundary(&self, x: f32, width: f32, chord: Option<&str>) {
        self.fill(
            self.rect(x, 158., width - x, 397.),
            0.,
            Color32::from_black_alpha(118),
        );
        for y in (158..494).step_by(16).chain([546]) {
            self.line((x, y as f32), (x, y as f32 + 9.), 2.5, GOLD);
        }
        // Keep the return cue below timed words, clear of pickups across the bar.
        let tip = (x + 10., 575.);
        self.line((x + 31., 562.), (x + 31., 575.), 3., GOLD);
        self.line((x + 31., 575.), tip, 3., GOLD);
        for y in [568., 582.] {
            self.line(tip, (x + 17., y), 3., GOLD);
        }
        if let Some(name) = chord {
            self.txt(x + 41., 572., Align2::LEFT_CENTER, name, 24., GOLD);
        }
    }

    fn diagram(&self, shape: &str, col: Color32) {
        let frets = shape.as_bytes();
        let base = if !frets.contains(&b'0')
            || *frets.iter().filter(|&&v| v != b'x').max().unwrap_or(&b'0') > b'4'
        {
            frets
                .iter()
                .filter(|&&v| v > b'0' && v <= b'9')
                .min()
                .copied()
                .unwrap_or(b'1')
                - b'0'
        } else {
            1
        };
        let barre =
            frets.iter().filter(|&&v| v == base + b'0').count() >= 2 && !frets.contains(&b'0');
        for j in 0..=4 {
            let y = 54. + j as f32 * 21.;
            self.line(
                (0., y),
                (105., y),
                if j == 0 && base == 1 { 3. } else { 1.3 },
                GREY,
            )
        }
        if base > 1 || barre {
            self.txt(-14., 65., Align2::RIGHT_CENTER, &base.to_string(), 16., col)
        }
        for (i, &v) in frets.iter().enumerate() {
            let u = i as f32 * 21.;
            self.line((u, 54.), (u, 138.), 1.2, GREY);
            if v == b'x' {
                self.txt(u, 36., Align2::CENTER_CENTER, "×", 18., col)
            } else if v == b'0' {
                self.p
                    .circle_stroke(self.pt(u, 36.), 4. * self.k, Stroke::new(1.7 * self.k, col));
            }
        }
        if barre {
            let j = frets.iter().position(|&v| v != b'x').unwrap();
            self.fill(
                self.rect(j as f32 * 21. - 7., 57., (5 - j) as f32 * 21. + 14., 15.),
                8.,
                col,
            )
        }
        for (i, &v) in frets.iter().enumerate() {
            if v > b'0' && v <= b'9' {
                self.p.circle_filled(
                    self.pt(i as f32 * 21., 64.5 + (v - b'0' - base) as f32 * 21.),
                    7.7 * self.k,
                    col,
                );
            }
        }
    }
}
pub fn small_diagram(p: &Painter, center: Pos2, shape: &str) {
    draw_diagram(p, center, 0.48, shape, MINT);
}

// Position the diagram in the parent layout, but scale both axes equally.
pub fn draw_diagram(p: &Painter, center: Pos2, k: f32, shape: &str, col: Color32) {
    let area = Rect::from_min_size(center - vec2(52.5, 82.) * k, vec2(105., 138.) * k);
    Canvas {
        p: p.clone(),
        area,
        x: k,
        y: k,
        k,
    }
    .diagram(shape, col);
}

pub fn time_at(s: &Song, t: f64, fraction: f32, zoom: f32) -> f64 {
    s.time(s.beat(t) + ((fraction * 1280. - HEAD) / (BEAT_WIDTH * zoom)) as f64)
        .clamp(0., s.duration)
}
pub fn drag_time(s: &Song, start: f64, dx_fraction: f32, zoom: f32) -> f64 {
    let beats = dx_fraction * 1280. / (BEAT_WIDTH * zoom);
    s.time(s.beat(start) - f64::from(beats))
        .clamp(0., s.duration)
}

struct LyricDisplay<'a> {
    primary: Option<&'a Line>,
    secondary: Option<&'a Line>,
    preview: Option<&'a Line>,
    promotion: f32,
}

fn lyric_display<'a>(lines: &'a [Line], ends: &[f64], t: f64) -> LyricDisplay<'a> {
    let index = ends.partition_point(|&end| end <= t);
    let first = lines.get(index);
    let previous_end = ends[..index].last().copied().unwrap_or(f64::NEG_INFINITY);
    let Some(line) =
        first.filter(|line| line.times[0] - t < 4.5 || line.times[0] - previous_end < 8.)
    else {
        return LyricDisplay {
            primary: None,
            secondary: None,
            preview: first,
            promotion: 0.,
        };
    };
    let next = lines[index + 1..]
        .iter()
        .find(|n| n.end() > t)
        .filter(|n| n.times[0] - line.end() < 8.);
    let secondary = next.filter(|n| n.times[0] <= t);
    // Derive motion from recording time so seeking and exports match playback.
    let promotion = if previous_end > line.times[0] && secondary.is_none() {
        (1. - (t - previous_end) / 0.16).clamp(0., 1.) as f32
    } else {
        0.
    };
    LyricDisplay {
        primary: Some(line),
        secondary,
        preview: next.filter(|_| secondary.is_none() && promotion == 0.),
        promotion,
    }
}

// Beats into the count-in. Negative while waiting for the first click.
pub fn count_beat(s: &Song, clock: Clock) -> f64 {
    (1. - (clock.remaining + s.lead(clock.t)) / s.count(clock.t)) * s.beats_per_bar as f64
}

// The fractional beat comes from the same clock as the audio and timeline.
// Don't extrapolate extra clicks into the lead-in or the recording's tail.
fn beat_phase(s: &Song, clock: Clock) -> Option<(usize, f32)> {
    let beat = if clock.remaining > 0. {
        count_beat(s, clock)
    } else {
        s.beat(clock.t)
    };
    if clock.done || beat < 0. || (clock.remaining <= 0. && beat >= s.grid.len() as f64) {
        return None;
    }
    Some((beat as usize % s.beats_per_bar, beat.fract() as f32))
}

// `r` is in the canvas's units.
fn draw_metronome(v: &Canvas, s: &Song, phase: Option<(usize, f32)>, r: Rect) {
    let beats = s.beats_per_bar;
    let grouped = s.beat_unit == 8 && beats.is_multiple_of(3);
    let group = if grouped { 3 } else { beats };
    let gap = 5.;
    let extra = 9.;
    let width = (r.width() - gap * (beats - 1) as f32 - extra * ((beats - 1) / group) as f32)
        / beats as f32;
    let left = |i: usize| r.left() + i as f32 * (width + gap) + (i / group) as f32 * extra;
    for i in 0..beats {
        let (fill, ink) = match phase {
            Some((active, fraction)) if active == i => {
                let accent = if i == 0 { GOLD } else { MINT };
                (accent.lerp_to_gamma(GRID, 0.35 * fraction), BG)
            }
            _ => (GRID, GREY),
        };
        v.fill(v.rect(left(i), r.top(), width, r.height()), 5., fill);
        v.txt(
            left(i) + width / 2.,
            r.center().y,
            Align2::CENTER_CENTER,
            &(i + 1).to_string(),
            17.,
            ink,
        );
    }
}

pub enum CountInMotion {
    Stationary,
    Scrolling,
}

impl CountInMotion {
    fn timeline_time(&self, clock: Clock) -> f64 {
        match self {
            Self::Stationary => clock.t,
            Self::Scrolling => clock.t - clock.remaining,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PracticeAids {
    pub visual_metronome: bool,
    pub hide_vocal_cues: bool,
    pub hide_lyrics: bool,
    pub hide_next_chord: bool,
    pub hide_chords: bool,
}

pub struct Display<'a> {
    pub guitar: &'a crate::guitar::Guitar,
    pub motion: CountInMotion,
    pub repeat: Option<(f64, f64)>,
    pub aids: PracticeAids,
}

struct PitchRows {
    weights: [f32; 128],
    offsets: [f32; 128],
}

impl PitchRows {
    fn new(passages: &[crate::song::PitchPassage], from: f64, to: f64) -> Self {
        // Ease between passages, holding the first grid through the intro
        // and the last through the outro, including when they are the same.
        let mut weights = [0_f32; 128];
        for (index, part) in passages.iter().enumerate() {
            let before = if index == 0 { 0. } else { part.start - to };
            let after = if index + 1 == passages.len() {
                0.
            } else {
                from - part.end
            };
            let distance = before.max(after);
            if distance >= 0.6 {
                continue;
            }
            let t = (1. - distance.max(0.) / 0.6) as f32;
            let weight = t * t * (3. - 2. * t);
            for &m in &part.pitches {
                weights[m as usize] = weights[m as usize].max(weight);
            }
        }

        // A used pitch gets a full row. Unused semitones get half a row
        // between pitches, so wider jumps still look wider.
        let mut above = [0_f32; 128];
        for i in (0..127).rev() {
            above[i] = above[i + 1].max(weights[i + 1]);
        }
        let mut below = 0_f32;
        let mut offsets = [0.; 128];
        let mut height = 0.;
        for (i, &weight) in weights.iter().enumerate() {
            let row = weight.max(0.5 * below.min(above[i]));
            offsets[i] = height + row * 0.5;
            height += row;
            below = below.max(weight);
        }
        // Keep roughly an octave and a half of diatonic melody in view.
        // Narrow phrases share the same scale instead of filling the panel.
        const MIN_ROWS: f32 = 14.;
        let viewport = height.max(MIN_ROWS);
        for offset in &mut offsets {
            *offset = 0.5 + (height * 0.5 - *offset) / viewport;
        }
        Self { weights, offsets }
    }

    fn labels(&self, height: f32, visible: &[bool; 128], key: &str) -> Vec<(usize, usize)> {
        // Pitches and key are both in chart coordinates. Transposition
        // moves them together, so scale membership stays the same.
        let in_key = |i| crate::guitar::in_major_key(i, key);
        let pitches: Vec<_> = (0..128)
            .rev()
            .filter(|&i| self.weights[i] >= 0.5 && (visible[i] || in_key(i)))
            .collect();
        // Keep a stable axis for the whole passage whenever possible. Stagger
        // close labels across the gutter before dropping any pitch guides.
        let place = |order: &[usize]| {
            let mut labels = Vec::new();
            for &i in order {
                if let Some(column) = (0..2).find(|&col| {
                    labels.iter().all(|&(j, c): &(usize, usize)| {
                        c != col || (self.offsets[i] - self.offsets[j]).abs() * height >= 13.
                    })
                }) {
                    labels.push((i, column));
                }
            }
            labels
        };
        let labels = place(&pitches);
        if labels.len() == pitches.len() {
            return labels;
        }
        // In very wide ranges, give pitches actually on screen first choice.
        let mut prioritized = pitches;
        prioritized.sort_by_key(|&i| (!visible[i], !in_key(i)));
        place(&prioritized)
    }
}

// Sizes and positions that depend on the screen. The timeline takes up y 158 to 555, and
// the lyrics follow below.
pub struct Look {
    pub width: f32,
    // Where the music is now, from the left edge.
    pub head: f32,
    pub beat_width: f32,
    pub note: f32,
    pub label: f32,
    // The least distance between pitch names in a column.
    pub label_gap: f32,
    pub lyric_rows: (f32, f32),
    pub preview: f32,
    pub shrink_long_lines: bool,
}

const WINDOW: Look = Look {
    width: 1280.,
    head: HEAD,
    beat_width: BEAT_WIDTH,
    note: 13.4,
    label: 12.,
    label_gap: 13.,
    lyric_rows: (617., 676.),
    preview: 25.,
    shrink_long_lines: false,
};

fn chord_at(s: &Song, beat: f64) -> usize {
    let beat = beat.max(0.);
    s.chords
        .partition_point(|&(bar, k, _)| ((bar - 1) * s.beats_per_bar + k - 1) as f64 <= beat)
        - 1
}

// The chord to play, the one after it, and whether that one is back at the loop's start.
// The next index is past the end during the final chord.
pub fn chord_cues(s: &Song, t: f64, repeat: Option<(f64, f64)>) -> (usize, usize, bool) {
    let now = chord_at(s, s.beat(t));
    match repeat {
        Some((start, end)) if now + 1 == s.chords.len() || s.chord(now + 1) >= s.beat(end) => {
            (now, chord_at(s, s.beat(start)), true)
        }
        _ => (now, now + 1, false),
    }
}

pub fn draw(p: &Painter, r: Rect, s: &Song, clock: Clock, zoom: f32, display: Display<'_>) {
    let (x, y) = (r.width() / 1280., r.height() / 720.);
    let v = Canvas {
        p: p.with_clip_rect(r),
        area: r,
        x,
        y,
        k: x.min(y),
    };
    v.fill(r, 0., BG);
    draw_header(&v, s, clock, &display);
    draw_music(&v, &WINDOW, s, clock, zoom, &display);
}

// The timeline fills y 248 to 572 of the handheld's 1024x768 top screen, with the lyrics
// below. The caller draws the rest.
#[cfg(feature = "sdl-host")]
pub fn draw_handheld(p: &Painter, r: Rect, s: &Song, clock: Clock, zoom: f32, display: Display) {
    const LOOK: Look = Look {
        width: 819.2,
        head: 200.,
        beat_width: 67.,
        note: 17.,
        label: 14.4,
        label_gap: 22.,
        lyric_rows: (631., 731.),
        preview: 34.,
        shrink_long_lines: true,
    };
    let y = 0.816;
    let v = Canvas {
        p: p.with_clip_rect(r),
        area: Rect::from_min_max(pos2(r.left(), r.top() + 248. - 158. * y), r.max),
        x: 1.25,
        y,
        k: 1.25,
    };
    draw_music(&v, &LOOK, s, clock, zoom, &display);
}

// The numbered beats of the bar on their own.
#[cfg(feature = "sdl-host")]
pub fn draw_beats(p: &Painter, r: Rect, s: &Song, clock: Clock) {
    let v = Canvas {
        p: p.clone(),
        area: Rect::from_min_size(Pos2::ZERO, r.size()),
        x: 1.,
        y: 1.,
        k: 1.3,
    };
    draw_metronome(&v, s, beat_phase(s, clock), r);
}

fn draw_header(v: &Canvas, s: &Song, clock: Clock, display: &Display<'_>) {
    let &Display {
        guitar,
        repeat,
        aids,
        ..
    } = display;
    let visual_metronome = aids.visual_metronome;
    let left = Align2::LEFT_CENTER;
    let t = clock.t;
    let counting = clock.remaining > 0.;
    let (now, next, looping) = chord_cues(s, t, repeat);
    for (slot, (i, xx, col, label)) in [
        (now, 38., MINT, if counting { "GET READY" } else { "PLAY" }),
        if looping {
            (next, 464., GOLD, "LOOP TO")
        } else {
            (next, 464., WHITE, "NEXT")
        },
    ]
    .into_iter()
    .enumerate()
    {
        if aids.hide_chords || (slot == 1 && aids.hide_next_chord) {
            continue;
        }
        if let Some((_, _, name)) = s.chords.get(i) {
            let (name, shape) = guitar.chord(name);
            v.txt(xx, 38., left, label, 18., col);
            v.txt(
                xx,
                99.,
                left,
                name,
                68f32.min(310. / name.chars().count().max(1) as f32),
                col,
            );
            if let Some(shape) = shape {
                draw_diagram(&v.p, v.pt(xx + 290.5, 82.), v.k, shape, col);
            }
        } else {
            v.txt(xx, 84., left, "Final chord", 32., GREY)
        }
    }
    if !aids.hide_chords {
        v.line((852., 25.), (852., 137.), 2., GRID);
        if !aids.hide_next_chord {
            v.line((426., 25.), (426., 137.), 2., GRID);
        }
    }
    let compact = visual_metronome && guitar.capo != 0;
    v.txt(
        890.,
        if compact { 23. } else { 43. },
        left,
        &s.title,
        29.,
        WHITE,
    );
    v.txt(
        890.,
        if compact { 57. } else { 89. },
        left,
        &s.sections[s.section(t)].1.to_uppercase(),
        18.,
        GOLD,
    );
    v.txt(
        1240.,
        if compact { 57. } else { 89. },
        Align2::RIGHT_CENTER,
        &format!(
            "{} major    /    {}/{}",
            guitar.sounding_key, s.beats_per_bar, s.beat_unit
        ),
        18.,
        GREY,
    );
    if guitar.capo != 0 {
        v.txt(
            890.,
            if compact { 85. } else { 119. },
            left,
            &format!("Capo {} · {} shapes", guitar.capo, guitar.shape_key),
            17.,
            MINT,
        );
    }
    let phase = visual_metronome.then(|| beat_phase(s, clock)).flatten();
    if visual_metronome {
        let area = Rect::from_min_size(pos2(890., 108.), vec2(350., 30.));
        draw_metronome(v, s, phase, area);
    } else {
        let progress_y = if guitar.capo == 0 { 120. } else { 141. };
        v.fill(v.rect(890., progress_y, 350., 5.), 2., GRID);
        v.fill(
            v.rect(890., progress_y, 350. * (t / s.duration) as f32, 5.),
            2.,
            MINT,
        );
    }
}

fn draw_slide(p: &Painter, mut points: Vec<Pos2>, width: f32, color: Color32) {
    let radius = width * 0.5;
    let last = points.len() - 1;
    // Inset the round caps to preserve a gap between separate attacks.
    let inset = |a: Pos2, b: Pos2| a.lerp(b, (radius / a.distance(b)).min(0.45));
    points[0] = inset(points[0], points[1]);
    points[last] = inset(points[last], points[last - 1]);

    let mut path = Vec::with_capacity(2 + 9 * (points.len() - 2));
    path.push(points[0]);
    // A short quadratic around each joint leaves the middle of the slide straight.
    for &[a, b, c] in points.array_windows() {
        let trim = |other| b.lerp(other, (width * 1.25 / b.distance(other)).min(0.48));
        let left = trim(a);
        let right = trim(c);
        for step in 0..=8 {
            let t = step as f32 / 8.;
            path.push(left.lerp(b, t).lerp(b.lerp(right, t), t));
        }
    }
    path.push(points[last]);
    p.add(Shape::line(path, Stroke::new(width, color)));
    for end in [points[0], points[last]] {
        p.circle_filled(end, radius, color);
    }
}

// The timeline with the lyrics below it.
fn draw_music(v: &Canvas, look: &Look, s: &Song, clock: Clock, zoom: f32, display: &Display<'_>) {
    let &Display {
        guitar,
        ref motion,
        repeat,
        aids,
    } = display;
    let x = v.x;
    let mid = Align2::CENTER_CENTER;
    let left = Align2::LEFT_CENTER;
    let t = clock.t;
    let counting = clock.remaining > 0.;
    let q = s.beat(motion.timeline_time(clock));
    let px = look.beat_width * zoom;
    let pos = |k: f64| look.head + (k - q) as f32 * px;
    let at = |a: f64| pos(s.beat(a));
    let j = chord_at(s, s.beat(t));
    let boundary = repeat.map(|(start, end)| (chord_at(s, s.beat(start)), end));
    let chords: &[_] = if aids.hide_chords {
        &[]
    } else if aids.hide_next_chord {
        &s.chords[..=j]
    } else {
        &s.chords[..]
    };
    let phase = aids
        .visual_metronome
        .then(|| beat_phase(s, clock))
        .flatten();
    v.fill(v.rect(0., 158., look.width, 397.), 0., PANEL);
    let timeline = s.timeline();
    let show_lyrics = !aids.hide_vocal_cues && !aids.hide_lyrics;
    let two_lanes = show_lyrics && timeline.two_lanes;
    let passages = if aids.hide_vocal_cues {
        &timeline.instrumental_passages
    } else {
        &timeline.all_passages
    };
    let rows = PitchRows::new(
        passages,
        s.time(q + f64::from((65. - look.head) / px)),
        s.time(q + f64::from((look.width - look.head) / px)),
    );
    // Reserve a third text row only for charts with simultaneous lyrics and lead.
    let shared = show_lyrics && timeline.lead_overlaps_lyrics;
    let label_y = match (shared, two_lanes) {
        (true, true) => 475.,
        (true, false) => 495.,
        _ => 523.,
    };
    let pitch_height = f32::min(188., label_y - 318.);
    let py = |m: usize| 289. + pitch_height * rows.offsets[m];
    // Allow one pixel for rounding when converting the lyric margins back to time.
    const LEFT: f32 = -300.;
    let right_edge = look.width + 220.;
    let from = s.time(q + f64::from((LEFT - look.head - 1.) / px));
    let to = s.time(q + f64::from((right_edge - look.head + 1.) / px));
    let visible_notes = |ends: &[f64], notes: &[crate::song::TimedNote]| {
        ends.partition_point(|&end| end < from)..notes.partition_point(|n| n.start <= to)
    };
    let vocal_notes = if aids.hide_vocal_cues {
        &[][..]
    } else {
        &s.notes[visible_notes(&timeline.note_ends, &s.notes)]
    };
    let instrumental_notes = s
        .instrumentals
        .iter()
        .zip(&timeline.instrumental_ends)
        .flat_map(|(part, ends)| &part.notes[visible_notes(ends, &part.notes)]);
    let mut visible = [false; 128];
    for n in vocal_notes.iter().chain(instrumental_notes.clone()) {
        if at(n.end) >= 65. && at(n.start) <= look.width {
            for pitch in n.pitches() {
                visible[pitch as usize] = true;
            }
        }
    }
    let labels = rows.labels(pitch_height * 13. / look.label_gap, &visible, &s.key);
    for &(m, _) in &labels {
        v.line(
            (66., py(m)),
            (look.width, py(m)),
            1.,
            GRID.gamma_multiply(rows.weights[m]),
        );
    }
    let meter = s.beats_per_bar;
    let center_x = look.width / 2.;
    for k in (q - look.head as f64 / px as f64).floor() as i32
        ..=((q + f64::from(look.width - look.head + 10.) / px as f64).ceil() as i32)
            .min(s.grid.len() as i32 - 1)
    {
        let x = pos(k as f64);
        let down = k % meter as i32 == 0;
        v.line(
            (x, 220.),
            (x, 555.),
            if down { 2. } else { 1. },
            if down {
                Color32::from_rgb(90, 112, 135)
            } else {
                GRID
            },
        );
        if down && k >= 0 {
            v.txt(
                x + 10.,
                249.,
                left,
                &(k as usize / meter + 1).to_string(),
                19.,
                WHITE,
            )
        } else {
            v.p.circle_filled(v.pt(x + 10., 249.), 2. * v.k, GREY);
        }
    }
    let first_chord = chord_at(s, q - f64::from(look.head / px));
    for (i, (_, _, name)) in chords.iter().enumerate().skip(first_chord) {
        let a = pos(s.chord(i));
        if a > look.width {
            break;
        }
        let z = if i + 1 < s.chords.len() {
            pos(s.chord(i + 1))
        } else {
            right_edge
        };
        if z < 0. {
            continue;
        }
        let on = i == j && !counting;
        v.fill(
            v.rect(a + 2., 165., (z - a - 5.).max(1.), 55.),
            7.,
            if on {
                Color32::from_rgb(32, 83, 81)
            } else {
                Color32::from_rgb(42, 63, 86)
            },
        );
        v.txt(
            (a + 14.).max(look.head + 13.).min(z - 85.).max(a + 5.),
            192.,
            left,
            guitar.chord(name).0,
            33f32.min((z - a) * 0.42),
            if on { MINT } else { WHITE },
        );
    }
    let note_color = |a, b, base| {
        if !counting && a <= t && t < b {
            GOLD
        } else {
            base
        }
    };
    let draw_note = |n: &crate::song::TimedNote, color| {
        if !n.slides.is_empty() {
            let points = n
                .points()
                .map(|(time, pitch)| v.pt(at(time), py(pitch as usize)))
                .collect();
            draw_slide(&v.p, points, look.note * v.y, color);
            return;
        }
        let l = at(n.start);
        v.fill(
            v.rect(
                l,
                py(n.pitch as usize) - look.note / 2.,
                (at(n.end) - l - 2.).max(3.),
                look.note,
            ),
            7.,
            color,
        );
    };
    for n in vocal_notes {
        draw_note(n, note_color(n.start, n.end, BLUE));
    }
    for n in instrumental_notes {
        if at(n.end) < 0. || at(n.start) > look.width {
            continue;
        }
        let color = note_color(n.start, n.end, LAVENDER);
        draw_note(n, color);
        let label = |x, pitch: u8, size| {
            v.txt(
                x,
                label_y,
                mid,
                crate::guitar::pitch_name(
                    i16::from(pitch) + i16::from(guitar.semitones),
                    &guitar.sounding_key,
                ),
                size,
                color,
            );
        };
        let size = 24. * zoom.min(1.);
        if n.slides.is_empty() {
            label((at(n.start) + at(n.end)) * 0.5, n.pitch, size);
            continue;
        }

        let mut x = at(n.start);
        let mut pitch = n.pitch;
        let mut previous_gap = f32::INFINITY;
        for &crate::song::Slide(_, to, target) in &n.slides {
            let next = at(to);
            let gap = next - x;
            label(x, pitch, size.min(previous_gap.min(gap) * 0.75));
            previous_gap = gap;
            x = next;
            pitch = target;
        }
        label(x, pitch, size.min(previous_gap * 0.75));
    }
    let mut right = [-10000.; 2];
    let timed_lyrics = if show_lyrics {
        let first = timeline.lyric_ends.partition_point(|&end| end < from);
        &s.lyrics[first..s.lyrics.partition_point(|line| line.times[0] <= to)]
    } else {
        &[]
    };
    for line in timed_lyrics {
        if at(line.end()) < LEFT || at(line.times[0]) > right_edge {
            continue;
        }
        let y = if line.lane == 1 {
            535.
        } else if two_lanes {
            505.
        } else {
            523.
        };
        let right = &mut right[line.lane];
        for (w, pair) in line.words.iter().zip(line.times.windows(2)) {
            let (a, z) = (pair[0], pair[1]);
            let gal = v.p.layout_no_wrap(
                w.clone(),
                FontId::proportional(23. * v.k * zoom.min(1.)),
                if !counting && a <= t && t < z {
                    GOLD
                } else {
                    WHITE
                },
            );
            let w = gal.size().x / x;
            let l = ((at(a) + at(z)) * 0.5 - w / 2.).max(*right + 6.);
            v.p.galley(v.pt(l, y) - vec2(0., gal.size().y / 2.), gal, WHITE);
            *right = l + w;
        }
    }
    v.fill(
        v.rect(0., 158., look.head, 397.),
        0.,
        Color32::from_black_alpha(125),
    );
    v.fill(v.rect(0., 158., 65., 397.), 0., BG);
    v.txt(10., 249., left, "BAR", 14., GREY);
    for (m, column) in labels {
        let pitch = m as i16 + i16::from(guitar.semitones);
        let n = crate::guitar::pitch_name(pitch, &guitar.sounding_key);
        let right = if column == 0 { 60. } else { 29. };
        v.line((right + 2., py(m)), (66., py(m)), 1., GRID);
        v.txt(
            right,
            py(m),
            Align2::RIGHT_CENTER,
            &format!("{n}{}", pitch.div_euclid(12) - 1),
            look.label,
            GREY,
        )
    }
    if let Some((index, end)) = boundary {
        let x = at(end);
        if x < look.width {
            let chord = (!aids.hide_chords && !aids.hide_next_chord)
                .then(|| guitar.chord(&s.chords[index].2).0);
            v.loop_boundary(x, look.width, chord);
        }
    }
    // Fade over the first third of the beat, keeping the cue clear of the lyrics.
    let pulse = phase.map_or(0., |(i, fraction)| {
        let strength = if i == 0 { 1. } else { 0.7 };
        strength * (1. - 3. * fraction).max(0.)
    });
    let head_color = GOLD.lerp_to_gamma(WHITE, pulse);
    if pulse > 0. {
        for (width, opacity) in [(32., 0.12), (16., 0.24)] {
            v.fill(
                v.rect(look.head - width / 2., 158., width, 337.),
                0.,
                GOLD.gamma_multiply(opacity * pulse),
            );
        }
    }
    v.line(
        (look.head, 158.),
        (look.head, 495.),
        3. + 4. * pulse,
        head_color,
    );
    let half_width = 11. + 7. * pulse;
    for (h, dy) in [(157., 14.), (560., -12.)] {
        v.p.add(Shape::convex_polygon(
            vec![
                v.pt(look.head - half_width, h),
                v.pt(look.head + half_width, h),
                v.pt(look.head, h + dy),
            ],
            head_color,
            Stroke::NONE,
        ));
    }
    if counting {
        let beat = count_beat(s, clock);
        let step = beat.max(0.).floor() as usize;
        let dx = (580. / meter as f32).min(114.);
        v.fill(
            v.rect(
                center_x - dx * meter as f32 / 2. - 20.,
                288.,
                dx * meter as f32 + 40.,
                173.,
            ),
            16.,
            BG,
        );
        v.txt(center_x, 320., mid, "COUNT-IN", 23., GOLD);
        for k in 0..meter {
            let u = center_x + (k as f32 + 0.5 - meter as f32 / 2.) * dx;
            v.fill(
                v.rect(u - dx * 0.4, 354., dx * 0.8, 84.),
                12.,
                if k == step && beat >= 0. { GOLD } else { GRID },
            );
            v.txt(
                u,
                396.,
                mid,
                &(k + 1).to_string(),
                44.,
                if k == step { BG } else { WHITE },
            );
        }
        if aids.hide_chords {
            return;
        }
        v.txt(
            center_x,
            625.,
            mid,
            &format!("Start on {}", guitar.chord(&s.chords[j].2).0),
            45.,
            MINT,
        );
        return;
    }
    let display = if aids.hide_lyrics {
        lyric_display(&[], &[], t)
    } else {
        lyric_display(&s.lyrics, &timeline.lyric_ends, t)
    };
    // Cue the next lead as it enters the timeline during a vocal rest.
    let instrumental = s.active_instrumental(t).or_else(|| {
        if display.primary.is_some() {
            return None;
        }
        s.instrumentals
            .iter()
            .filter(|part| part.notes[0].start > t && at(part.notes[0].start) <= look.width)
            .min_by(|a, b| a.notes[0].start.total_cmp(&b.notes[0].start))
    });
    if let Some(part) = instrumental {
        if display.primary.is_none() {
            v.txt(center_x, 615., mid, &part.name, 40., LAVENDER);
            return;
        }
        // Keep both karaoke rows in place through lead-ins and short rests.
        v.txt(center_x, 574., mid, &part.name, 21., LAVENDER);
    }
    if aids.hide_lyrics {
        return;
    }
    let preview = |line: &Line, y: f32| {
        let text = line.words.join(" ");
        let mut size = look.preview;
        if look.shrink_long_lines {
            let font = FontId::proportional(size * v.k);
            let width = v.p.layout_no_wrap(text.clone(), font, GREY).size().x;
            size *= ((look.width - 32.) * v.x / width).min(1.);
        }
        v.txt(center_x, y, mid, &text, size, GREY);
    };
    let draw_line = |l: &Line, y: f32, size: f32, scale: f32, upcoming: Color32| {
        let mut job = egui::text::LayoutJob::default();
        for (i, w) in l.words.iter().enumerate() {
            let col = if t < l.times[i] {
                upcoming
            } else if t < l.times[i + 1] {
                GOLD
            } else {
                GREY
            };
            job.append(
                w,
                if i == 0 { 0. } else { 12. * v.k },
                TextFormat::simple(FontId::proportional(size * v.k), col),
            );
        }
        let g = v.p.layout_job(job);
        let center = v.pt(center_x, y);
        let room = (look.width - 32.) * v.x;
        let scale = if look.shrink_long_lines {
            scale.min(room / g.size().x)
        } else {
            scale
        };
        let mut text = epaint::TextShape::new(center - g.size() * 0.5, g, WHITE);
        if scale != 1. {
            text.transform(emath::TSTransform::new(
                center.to_vec2() * (1. - scale),
                scale,
            ));
        }
        v.p.add(text);
    };
    if let Some(line) = display.primary {
        let (first, second_row) = look.lyric_rows;
        let k = display.promotion;
        // Scale the finished text while it grows. A new font size in every frame
        // would add every letter to the font texture again.
        draw_line(
            line,
            first + (second_row - first) * k,
            48.,
            1. - k / 8.,
            WHITE,
        );
        if let Some(second) = display.secondary {
            draw_line(second, second_row, 42., 1., WHITE);
        } else if let Some(next) = display.preview {
            // Keep the pickup in place when its first word lights up.
            if next.times[0] < line.end() {
                draw_line(next, second_row, 42., 1., GREY);
            } else {
                preview(next, second_row + 6.)
            }
        }
    } else {
        let sec = s.section(t);
        let label = &s.sections[sec].1;
        v.txt(
            center_x,
            615.,
            mid,
            if repeat.is_none() && !aids.hide_chords && j + 1 == s.chords.len() {
                "Let it ring"
            } else if label.contains("Verse") || label.contains("Refrain") {
                "Instrumental"
            } else {
                label
            },
            40.,
            MINT,
        );
        if let Some(next) = display.preview {
            preview(next, look.lyric_rows.1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_diagrams_keep_square_fret_cells() {
        let song = Song::load(std::path::Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        let guitar = crate::guitar::Guitar::new(&song, 0, 0);
        let ctx = Context::default();
        setup(&ctx);
        for width in [960., 1280., 2560.] {
            let area = Rect::from_min_size(Pos2::ZERO, vec2(width, 720.));
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(area),
                    ..Default::default()
                },
                |ui| {
                    draw(
                        ui.painter(),
                        area,
                        &song,
                        Clock::default(),
                        1.,
                        Display {
                            guitar: &guitar,
                            motion: CountInMotion::Stationary,
                            repeat: None,
                            aids: PracticeAids::default(),
                        },
                    );
                },
            );
            output.textures_delta.clear();
            let mut frets = 0;
            let mut strings = 0;
            let cell = 21. * (width / 1280.).min(1.);
            for item in output.shapes {
                if let Shape::LineSegment {
                    points: [a, b],
                    stroke,
                } = item.shape
                {
                    if a.y >= 158. || stroke.color != GREY {
                        continue;
                    }
                    if a.y == b.y {
                        assert!(((b.x - a.x) / 5. - cell).abs() < 0.01);
                        frets += 1;
                    } else {
                        assert!(((b.y - a.y) / 4. - cell).abs() < 0.01);
                        strings += 1;
                    }
                }
            }
            assert_eq!((frets, strings), (10, 12));
        }
    }

    #[test]
    fn pitch_rows_follow_whole_passages_and_ease_between_them() {
        let parts = [
            crate::song::PitchPassage {
                start: 0.,
                end: 10.,
                pitches: vec![72, 84],
            },
            crate::song::PitchPassage {
                start: 11.,
                end: 20.,
                pitches: vec![48, 60],
            },
        ];
        let rows = |from, to| PitchRows::new(&parts, from, to);
        let high = rows(2., 8.);
        assert_eq!(high.offsets, rows(4., 10.).offsets);
        assert_eq!(high.weights[48], 0.);
        let both = rows(8., 12.);
        assert_eq!(both.weights[48], 1.);
        assert_eq!(both.weights[84], 1.);
        let entering = rows(6., 10.7);
        assert!(high.offsets[72] > entering.offsets[72]);
        assert!(entering.offsets[72] > both.offsets[72]);
        let low = rows(11., 17.);
        assert_eq!(low.weights[84], 0.);
        assert_eq!(low.offsets[48], high.offsets[72]);
        for from in [20.3, 22., 60.] {
            let outro = rows(from, from + 4.);
            assert_eq!(outro.weights, low.weights);
            assert_eq!(outro.offsets, low.offsets);
        }
    }

    #[test]
    fn single_grid_is_stable_through_intro_and_outro() {
        let part = crate::song::PitchPassage {
            start: 20.,
            end: 30.,
            pitches: vec![60, 64, 67],
        };
        let rows = |t| PitchRows::new(std::slice::from_ref(&part), t, t + 4.);
        let first = rows(20.);
        for t in [-6., 0., 15.7, 16., 30.3, 60.] {
            let grid = rows(t);
            assert_eq!(grid.weights, first.weights);
            assert_eq!(grid.offsets, first.offsets);
            assert_eq!(grid.labels(188., &[false; 128], "C").len(), 3);
        }
    }

    #[test]
    fn compatible_passages_keep_exactly_the_same_rows_across_rests() {
        let mut song =
            Song::load(std::path::Path::new("sample_songs/old-dan-tucker.json")).unwrap();
        song.notes = vec![
            (1., 2., 55).into(),
            (3., 5., 64).into(),
            (11., 13., 60).into(),
            (20., 22., 65).into(),
        ];
        song.instrumentals = vec![
            crate::song::Instrumental {
                name: "Low".into(),
                notes: vec![(25., 28., 46).into(), (28., 30., 52).into()],
            },
            crate::song::Instrumental {
                name: "High".into(),
                notes: vec![(34., 37., 86).into()],
            },
        ];
        let parts = &song.timeline().all_passages;
        assert_eq!(parts.len(), 2);
        let rows = |t| PitchRows::new(parts, t, t + 4.);
        let first = rows(1.);
        assert_eq!(first.weights[46], 1.);
        assert_eq!(first.weights[86], 0.);
        for t in [5., 5.3, 6., 10., 14., 20., 25.] {
            assert_eq!(rows(t).offsets, first.offsets);
        }
        assert_eq!(rows(34.).weights[46], 0.);
    }

    #[test]
    fn neighboring_pitches_keep_labels_even_in_a_short_panel() {
        let part = crate::song::PitchPassage {
            start: 1.,
            end: 5.,
            pitches: vec![54, 56, 57, 59, 60, 61],
        };
        let rows = PitchRows::new(std::slice::from_ref(&part), 0., 3.);
        let guides = rows.labels(188., &[false; 128], "A");
        assert!(guides.iter().any(|&(m, _)| m == 61));
        assert!(!guides.iter().any(|&(m, _)| m == 60));
        for height in [157., 177., 188.] {
            let labels = rows.labels(height, &[true; 128], "A");
            assert_eq!(labels.len(), part.pitches.len());
            for &(i, col) in &labels {
                for &(j, other) in &labels {
                    if i != j && col == other {
                        assert!((rows.offsets[i] - rows.offsets[j]).abs() * height >= 13.);
                    }
                }
            }
        }
    }

    #[test]
    fn dense_pitch_labels_prioritize_visible_notes() {
        let part = crate::song::PitchPassage {
            start: 1.,
            end: 5.,
            pitches: (44..=86).collect(),
        };
        let rows = PitchRows::new(std::slice::from_ref(&part), 0., 3.);
        let mut visible = [false; 128];
        visible[59] = true;
        visible[61] = true;
        visible[60] = true;
        let labels = rows.labels(157., &visible, "A");
        assert!(labels.contains(&(61, 0)));
        assert!(labels.contains(&(59, 1)));
    }

    #[test]
    fn fonts_cover_every_character_in_the_interface() {
        let ctx = Context::default();
        setup(&ctx);
        ctx.run_ui(Default::default(), |_| {})
            .textures_delta
            .clear();
        let sources = [
            include_str!("main.rs"),
            include_str!("sheet.rs"),
            include_str!("toolbar.rs"),
            include_str!("view.rs"),
            include_str!("mixer.rs"),
        ];
        let mut missing: Vec<char> = sources
            .iter()
            .flat_map(|source| source.chars())
            .filter(|c| !c.is_ascii())
            .filter(|&c| !ctx.fonts_mut(|f| f.has_glyph(&FontId::proportional(20.), c)))
            .collect();
        missing.sort();
        missing.dedup();
        assert!(missing.is_empty(), "{missing:?}");
    }

    fn lyric_display(lines: &[Line], t: f64) -> LyricDisplay<'_> {
        let ends = crate::song::release_index(lines.iter().map(Line::end));
        super::lyric_display(lines, &ends, t)
    }

    #[test]
    fn visual_metronome_tracks_count_in_and_chart_beats() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        song.grid = vec![0.25, 0.75, 1.25, 1.75, 2.25, 2.75, 3.25, 3.75];
        let phase = |s: &Song, t, remaining| {
            beat_phase(
                s,
                Clock {
                    t,
                    remaining,
                    ..Default::default()
                },
            )
        };
        assert_eq!(phase(&song, 0., 2.), None);
        assert_eq!(phase(&song, 0., 1.75), Some((0, 0.)));
        assert_eq!(phase(&song, 0., 0.25), Some((3, 0.)));
        assert_eq!(phase(&song, 0., 0.), None);
        assert_eq!(phase(&song, 0.25, 0.), Some((0, 0.)));
        assert_eq!(phase(&song, 2., 0.), Some((3, 0.5)));
        assert_eq!(phase(&song, 2.25, 0.), Some((0, 0.)));
        assert_eq!(phase(&song, 4.25, 0.), None);

        song.beats_per_bar = 6;
        song.beat_unit = 8;
        song.grid = vec![0., 0.25, 0.5, 0.875, 1.125, 1.375, 1.625, 1.875];
        assert_eq!(phase(&song, 0.6875, 0.), Some((2, 0.5)));
        assert_eq!(phase(&song, 1.375, 0.), Some((5, 0.)));
        assert_eq!(phase(&song, 1.625, 0.), Some((0, 0.)));
    }

    #[test]
    fn count_in_holds_the_selected_position_only_in_the_player() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        for t in [0., song.bar(8), 22.6] {
            let count = song.count(t);
            for remaining in [count, count / 2., 0.01, 0.] {
                let clock = Clock {
                    t,
                    remaining,
                    done: false,
                };
                assert_eq!(CountInMotion::Stationary.timeline_time(clock), t);
                assert_eq!(CountInMotion::Scrolling.timeline_time(clock), t - remaining);
            }
        }
    }

    #[test]
    fn short_rests_keep_the_next_lyric_visible() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        let mut lines = song.lyrics;
        // A rest beyond the normal lead-in should retain the next preview.
        let end = *lines[0].times.last().unwrap();
        let shift = end + 6. - lines[1].times[0];
        for line in &mut lines[1..] {
            for time in &mut line.times {
                *time += shift;
            }
        }
        let before = lyric_display(&lines, end - 0.01);
        assert!(std::ptr::eq(before.primary.unwrap(), &lines[0]));
        assert!(std::ptr::eq(before.preview.unwrap(), &lines[1]));
        for t in [end, end + 0.1, end + 5.99, end + 6.] {
            assert!(std::ptr::eq(
                lyric_display(&lines, t).primary.unwrap(),
                &lines[1]
            ));
        }
    }

    #[test]
    fn solo_shows_section_until_vocal_lead_in() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        let opening = lyric_display(&song.lyrics, 1.);
        assert!(opening.primary.is_none());
        assert!(std::ptr::eq(
            opening.preview.unwrap(),
            lyric_display(&song.lyrics, 3.).primary.unwrap()
        ));
        let end = lyric_display(&song.lyrics, song.duration);
        assert!(end.primary.is_none() && end.preview.is_none());
    }

    #[test]
    fn overlapping_lyrics_skip_finished_lines_and_promote_pickups() {
        let mut lines = Song::load("sample_songs/old-dan-tucker.json".as_ref())
            .unwrap()
            .lyrics;
        lines.truncate(3);
        for (line, times) in lines.iter_mut().zip([[1., 5.], [2., 3.], [4., 6.]]) {
            line.words.truncate(1);
            line.times = times.to_vec();
        }
        let at = |t| lyric_display(&lines, t);
        assert_eq!(at(2.).secondary.unwrap().end(), 3.);
        assert!(at(2.).preview.is_none());
        assert_eq!(at(3.).primary.unwrap().end(), 5.);
        assert_eq!(at(3.).promotion, 0.);
        assert_eq!(at(3.).preview.unwrap().end(), 6.);
        assert_eq!(at(4.).secondary.unwrap().end(), 6.);
        assert_eq!(at(5.).primary.unwrap().end(), 6.);
        assert_eq!(at(5.).promotion, 1.);
        assert_eq!(at(5.2).promotion, 0.);
        assert!(at(6.).primary.is_none());
    }
}
