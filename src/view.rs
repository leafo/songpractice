use crate::{
    audio::Clock,
    song::{Line, Song},
};
use eframe::egui::{self, *};
pub const BG: Color32 = Color32::from_rgb(16, 25, 37);
pub const MINT: Color32 = Color32::from_rgb(112, 226, 199);
pub const GOLD: Color32 = Color32::from_rgb(255, 202, 112);
pub const WHITE: Color32 = Color32::from_rgb(247, 245, 237);
pub const GREY: Color32 = Color32::from_rgb(168, 186, 201);
const PANEL: Color32 = Color32::from_rgb(25, 40, 57);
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
    fn loop_boundary(&self, x: f32, chord: Option<&str>) {
        self.fill(
            self.rect(x, 158., 1280. - x, 397.),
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

    fn diagram(&self, x: f32, shape: &str, col: Color32) {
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
                (x, y),
                (x + 105., y),
                if j == 0 && base == 1 { 3. } else { 1.3 },
                GREY,
            )
        }
        if base > 1 || barre {
            self.txt(
                x - 14.,
                65.,
                Align2::RIGHT_CENTER,
                &base.to_string(),
                16.,
                col,
            )
        }
        for (i, &v) in frets.iter().enumerate() {
            let u = x + i as f32 * 21.;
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
                self.rect(
                    x + j as f32 * 21. - 7.,
                    57.,
                    (5 - j) as f32 * 21. + 14.,
                    15.,
                ),
                8.,
                col,
            )
        }
        for (i, &v) in frets.iter().enumerate() {
            if v > b'0' && v <= b'9' {
                self.p.circle_filled(
                    self.pt(x + i as f32 * 21., 64.5 + (v - b'0' - base) as f32 * 21.),
                    7.7 * self.k,
                    col,
                );
            }
        }
    }
}
pub fn small_diagram(p: &Painter, center: Pos2, shape: &str) {
    let k = 0.48;
    let area = Rect::from_min_size(center - vec2(52.5, 82.) * k, vec2(105., 138.) * k);
    Canvas {
        p: p.clone(),
        area,
        x: k,
        y: k,
        k,
    }
    .diagram(0., shape, MINT);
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

fn draw_metronome(v: &Canvas, s: &Song, phase: Option<(usize, f32)>) {
    let beats = s.beats_per_bar;
    let grouped = s.beat_unit == 8 && beats.is_multiple_of(3);
    let group = if grouped { 3 } else { beats };
    let gap = 5.;
    let extra = 9.;
    let width =
        (350. - gap * (beats - 1) as f32 - extra * ((beats - 1) / group) as f32) / beats as f32;
    let left = |i: usize| 890. + i as f32 * (width + gap) + (i / group) as f32 * extra;
    for i in 0..beats {
        let (fill, ink) = match phase {
            Some((active, fraction)) if active == i => {
                let accent = if i == 0 { GOLD } else { MINT };
                (accent.lerp_to_gamma(GRID, 0.35 * fraction), BG)
            }
            _ => (GRID, GREY),
        };
        v.fill(v.rect(left(i), 108., width, 30.), 5., fill);
        v.txt(
            left(i) + width / 2.,
            123.,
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

pub fn draw(p: &Painter, r: Rect, s: &Song, clock: Clock, zoom: f32, display: Display<'_>) {
    let Display {
        guitar,
        motion,
        repeat,
        aids,
    } = display;
    let visual_metronome = aids.visual_metronome;
    let (x, y) = (r.width() / 1280., r.height() / 720.);
    let cv = Canvas {
        p: p.with_clip_rect(r),
        area: r,
        x,
        y,
        k: x.min(y),
    };
    let v = &cv;
    let mid = Align2::CENTER_CENTER;
    let left = Align2::LEFT_CENTER;
    let t = clock.t;
    let counting = clock.remaining > 0.;
    let q = s.beat(motion.timeline_time(clock));
    let px = BEAT_WIDTH * zoom;
    let pos = |k: f64| HEAD + (k - q) as f32 * px;
    let at = |a: f64| pos(s.beat(a));
    let chord_at = |beat: f64| {
        let beat = beat.max(0.);
        s.chords
            .partition_point(|&(bar, k, _)| ((bar - 1) * s.beats_per_bar + k - 1) as f64 <= beat)
            - 1
    };
    let j = chord_at(s.beat(t));
    let boundary = repeat.map(|(start, end)| (chord_at(s.beat(start)), end));
    let return_next =
        boundary.filter(|&(_, end)| j + 1 == s.chords.len() || s.chord(j + 1) >= s.beat(end));
    // Filter the header and timeline together so the grid cannot give away a chord.
    let chords: &[_] = if aids.hide_chords {
        &[]
    } else if aids.hide_next_chord {
        &s.chords[..=j]
    } else {
        &s.chords[..]
    };
    v.fill(r, 0., BG);
    for (slot, (i, xx, col, label)) in [
        (j, 38., MINT, if counting { "GET READY" } else { "PLAY" }),
        if let Some((index, _)) = return_next {
            (index, 464., GOLD, "LOOP TO")
        } else {
            (j + 1, 464., WHITE, "NEXT")
        },
    ]
    .into_iter()
    .enumerate()
    {
        if aids.hide_chords || (slot == 1 && aids.hide_next_chord) {
            continue;
        }
        if let Some((_, _, name)) = chords.get(i) {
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
                v.diagram(xx + 238., shape, col);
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
        draw_metronome(v, s, phase);
    } else {
        let progress_y = if guitar.capo == 0 { 120. } else { 141. };
        v.fill(v.rect(890., progress_y, 350., 5.), 2., GRID);
        v.fill(
            v.rect(890., progress_y, 350. * (t / s.duration) as f32, 5.),
            2.,
            MINT,
        );
    }
    v.fill(v.rect(0., 158., 1280., 397.), 0., PANEL);
    let timeline = s.timeline();
    let show_lyrics = !aids.hide_vocal_cues && !aids.hide_lyrics;
    let two_lanes = show_lyrics && timeline.two_lanes;
    let rows = if aids.hide_vocal_cues {
        &timeline.instrumental_rows
    } else {
        &timeline.all_rows
    };
    // Reserve a third text row only for charts with simultaneous lyrics and lead.
    let shared = show_lyrics && timeline.lead_overlaps_lyrics;
    let label_y = match (shared, two_lanes) {
        (true, true) => 475.,
        (true, false) => 495.,
        _ => 523.,
    };
    let pitch_height = f32::min(188., label_y - 318.);
    let py = |m: u8| 289. + pitch_height * rows.offsets[m as usize];
    for &m in &rows.pitches {
        v.line((66., py(m)), (1280., py(m)), 1., GRID)
    }
    let meter = s.beats_per_bar;
    for k in (q - HEAD as f64 / px as f64).floor() as i32
        ..=((q + 930. / px as f64).ceil() as i32).min(s.grid.len() as i32 - 1)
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
    let first_chord = chord_at(q - f64::from(HEAD / px));
    for (i, (_, _, name)) in chords.iter().enumerate().skip(first_chord) {
        let a = pos(s.chord(i));
        if a > 1280. {
            break;
        }
        let z = if i + 1 < s.chords.len() {
            pos(s.chord(i + 1))
        } else {
            1500.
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
            (a + 14.).max(HEAD + 13.).min(z - 85.).max(a + 5.),
            192.,
            left,
            guitar.chord(name).0,
            33f32.min((z - a) * 0.42),
            if on { MINT } else { WHITE },
        );
    }
    let draw_note = |&(a, z, m): &crate::song::TimedNote, color: Color32| {
        let l = at(a);
        let end = at(z);
        if end < 0. || l > 1280. {
            return;
        }
        v.fill(
            v.rect(l, py(m) - 6.7, (end - l - 2.).max(3.), 13.4),
            7.,
            if !counting && a <= t && t < z {
                GOLD
            } else {
                color
            },
        );
    };
    // Allow one pixel for rounding when converting the lyric margins back to time.
    const LEFT: f32 = -300.;
    const RIGHT: f32 = 1500.;
    let from = s.time(q + f64::from((LEFT - HEAD - 1.) / px));
    let to = s.time(q + f64::from((RIGHT - HEAD + 1.) / px));
    let visible_notes = |ends: &[f64], notes: &[crate::song::TimedNote]| {
        ends.partition_point(|&end| end < from)..notes.partition_point(|n| n.0 <= to)
    };
    if !aids.hide_vocal_cues {
        for note in &s.notes[visible_notes(&timeline.note_ends, &s.notes)] {
            draw_note(note, BLUE);
        }
    }
    for note @ &(a, z, m) in s
        .instrumentals
        .iter()
        .zip(&timeline.instrumental_ends)
        .flat_map(|(part, ends)| &part.notes[visible_notes(ends, &part.notes)])
    {
        draw_note(note, LAVENDER);
        let center = (at(a) + at(z)) * 0.5;
        if !(-30. ..=1310.).contains(&center) {
            continue;
        }
        let color = if !counting && a <= t && t < z {
            GOLD
        } else {
            LAVENDER
        };
        v.txt(
            center,
            label_y,
            mid,
            crate::guitar::pitch_name(
                i16::from(m) + i16::from(guitar.semitones),
                &guitar.sounding_key,
            ),
            24. * zoom.min(1.),
            color,
        );
    }
    let mut right = [-10000.; 2];
    let timed_lyrics = if show_lyrics {
        let first = timeline.lyric_ends.partition_point(|&end| end < from);
        &s.lyrics[first..s.lyrics.partition_point(|line| line.times[0] <= to)]
    } else {
        &[]
    };
    for line in timed_lyrics {
        if at(line.end()) < LEFT || at(line.times[0]) > RIGHT {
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
        v.rect(0., 158., HEAD, 397.),
        0.,
        Color32::from_black_alpha(125),
    );
    v.fill(v.rect(0., 158., 65., 397.), 0., BG);
    v.txt(10., 249., left, "BAR", 14., GREY);
    for &m in &rows.pitches {
        let pitch = i16::from(m) + i16::from(guitar.semitones);
        let n = crate::guitar::pitch_name(pitch, &guitar.sounding_key);
        v.txt(
            10.,
            py(m),
            left,
            &format!("{n}{}", pitch.div_euclid(12) - 1),
            13.,
            GREY,
        )
    }
    if let Some((index, end)) = boundary {
        let x = at(end);
        if x < 1280. {
            let chord = (!aids.hide_chords && !aids.hide_next_chord)
                .then(|| guitar.chord(&s.chords[index].2).0);
            v.loop_boundary(x, chord);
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
                v.rect(HEAD - width / 2., 158., width, 337.),
                0.,
                GOLD.gamma_multiply(opacity * pulse),
            );
        }
    }
    v.line((HEAD, 158.), (HEAD, 495.), 3. + 4. * pulse, head_color);
    let half_width = 11. + 7. * pulse;
    for (h, dy) in [(157., 14.), (560., -12.)] {
        v.p.add(Shape::convex_polygon(
            vec![
                v.pt(HEAD - half_width, h),
                v.pt(HEAD + half_width, h),
                v.pt(HEAD, h + dy),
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
                640. - dx * meter as f32 / 2. - 20.,
                288.,
                dx * meter as f32 + 40.,
                173.,
            ),
            16.,
            BG,
        );
        v.txt(640., 320., mid, "COUNT-IN", 23., GOLD);
        for k in 0..meter {
            let u = 640. + (k as f32 + 0.5 - meter as f32 / 2.) * dx;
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
            640.,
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
            .filter(|part| part.notes[0].0 > t && at(part.notes[0].0) <= 1280.)
            .min_by(|a, b| a.notes[0].0.total_cmp(&b.notes[0].0))
    });
    if let Some(part) = instrumental {
        if display.primary.is_none() {
            v.txt(640., 615., mid, &part.name, 40., LAVENDER);
            return;
        }
        // Keep both karaoke rows in place through lead-ins and short rests.
        v.txt(640., 574., mid, &part.name, 21., LAVENDER);
    }
    if aids.hide_lyrics {
        return;
    }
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
        let center = v.pt(640., y);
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
        let k = display.promotion;
        // Scale the finished text while it grows. A new font size in every frame
        // would add every letter to the font texture again.
        draw_line(line, 617. + 59. * k, 48., 1. - k / 8., WHITE);
        if let Some(second) = display.secondary {
            draw_line(second, 676., 42., 1., WHITE);
        } else if let Some(next) = display.preview {
            // Keep the pickup in place when its first word lights up.
            if next.times[0] < line.end() {
                draw_line(next, 676., 42., 1., GREY);
            } else {
                v.txt(640., 682., mid, &next.words.join(" "), 25., GREY)
            }
        }
    } else {
        let sec = s.section(t);
        let label = &s.sections[sec].1;
        v.txt(
            640.,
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
            v.txt(640., 676., mid, &next.words.join(" "), 25., GREY)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
