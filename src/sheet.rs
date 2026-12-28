// A sheet is laid out in reading order, down each column before the next page.
use crate::{
    guitar::Guitar,
    song::{Line, Song},
    toolbar::toggle_fullscreen,
    view::{GOLD, GREY, GRID, MINT, WHITE, small_diagram},
};
use egui::*;

pub struct Sheet {
    pub size: usize,
    pub columns: usize,
    pub diagrams: bool,
    offset: f32,
    layout: Option<SheetLayout>,
}

impl Default for Sheet {
    fn default() -> Self {
        Self {
            size: 100,
            columns: 0,
            diagrams: true,
            offset: 0.,
            layout: None,
        }
    }
}

#[derive(PartialEq)]
struct LayoutKey {
    song: usize,
    capo: usize,
    semitones: i8,
    viewport: Vec2,
    scale: f32,
    font: f32,
    columns: usize,
    diagrams: bool,
}

struct SheetLayout {
    key: LayoutKey,
    pages: usize,
    diagrams: Vec<(Pos2, String)>,
    rules: Vec<(Pos2, Pos2)>,
    stride: f32,
    items: Vec<Item>,
}

pub struct Item {
    pub pos: Pos2,
    pub text: String,
    pub size: f32,
    pub color: Color32,
}

impl Sheet {
    pub fn page_label(&self) -> String {
        self.layout.as_ref().map_or_else(String::new, |l| {
            format!(
                "{}  /  {}",
                (self.offset / l.stride).round() as usize + 1,
                l.pages
            )
        })
    }

    pub fn show(&mut self, ui: &mut Ui, index: usize, song: &Song, guitar: &Guitar) {
        let viewport = ui.available_size();
        let font = self.size as f32 * 0.21;
        let columns = if self.columns == 0 {
            (viewport.x / (font * 22.)).floor().clamp(1., 3.) as usize
        } else {
            self.columns
        };
        let key = LayoutKey {
            song: index,
            capo: guitar.capo,
            semitones: guitar.semitones,
            viewport,
            scale: ui.ctx().pixels_per_point(),
            font,
            columns,
            diagrams: self.diagrams,
        };
        let mut scroll = ScrollArea::vertical().id_salt("sheet").auto_shrink(false);
        if self.layout.as_ref().is_none_or(|l| l.key != key) {
            let old_page = self
                .layout
                .as_ref()
                .filter(|l| l.key.song == index)
                .map_or(0., |l| (self.offset / l.stride).round());
            let layout = SheetLayout::new(ui.painter(), key, song, guitar);
            self.offset = old_page.min((layout.pages - 1) as f32) * layout.stride;
            scroll = scroll.vertical_scroll_offset(self.offset);
            self.layout = Some(layout);
            ui.ctx().request_repaint();
        }
        let layout = self.layout.as_ref().unwrap();
        if !ui.ctx().egui_wants_keyboard_input() && !Popup::is_any_open(ui.ctx()) {
            let key = |mods, k| ui.input_mut(|i| i.consume_key(mods, k));
            // After a partial wheel scroll, go to the nearest page edge in the
            // requested direction. Allow a point for pixel rounding.
            let next = ((self.offset + 1.) / layout.stride).floor() + 1.;
            let previous = ((self.offset - 1.) / layout.stride).ceil() - 1.;
            let target = if key(Modifiers::NONE, Key::Home) {
                Some(0.)
            } else if key(Modifiers::SHIFT, Key::Space) || key(Modifiers::NONE, Key::PageUp) {
                Some(previous)
            } else if key(Modifiers::NONE, Key::Space) || key(Modifiers::NONE, Key::PageDown) {
                Some(next)
            } else {
                None
            };
            if let Some(n) = target {
                scroll = scroll
                    .vertical_scroll_offset(n.clamp(0., (layout.pages - 1) as f32) * layout.stride);
            }
            if key(Modifiers::NONE, Key::F) {
                toggle_fullscreen(ui.ctx());
            }
        }
        let result = scroll.show_viewport(ui, |ui, visible| {
            let height = (layout.pages - 1) as f32 * layout.stride + viewport.y;
            ui.set_min_height(height);
            let origin = ui.min_rect().min.to_vec2();
            let p = ui.painter();
            for item in &layout.items {
                if item.pos.y + 90. < visible.top() || item.pos.y > visible.bottom() {
                    continue;
                }
                let at = item.pos + origin;
                p.text(
                    at,
                    Align2::LEFT_TOP,
                    &item.text,
                    FontId::proportional(item.size),
                    item.color,
                );
            }
            for (pos, shape) in &layout.diagrams {
                small_diagram(p, *pos + origin, shape);
            }
            for &(a, b) in &layout.rules {
                p.line_segment([a + origin, b + origin], Stroke::new(1., GRID));
            }
        });
        if self.offset != result.state.offset.y {
            self.offset = result.state.offset.y;
            ui.ctx().request_repaint();
        }
    }
}

// Keep a chord and its word together when wrapping. A change after the last
// word gets its own slot, so a turnaround never lands on the next lyric.
#[derive(Clone, Default)]
pub struct Token<'a> {
    pub word: &'a str,
    pub chords: Vec<String>,
}

pub fn section_lines<'a>(
    song: &'a Song,
    guitar: &'a Guitar,
    section: usize,
    lines: &[&'a Line],
) -> Vec<Vec<Token<'a>>> {
    let start = song.sections[section].0;
    let end = song
        .sections
        .get(section + 1)
        .map_or(song.bars() + 1, |s| s.0);
    // Include the chord held across a section boundary even if it began earlier.
    let first = song
        .chords
        .partition_point(|&(bar, beat, _)| (bar, beat) <= (start, 1))
        - 1;
    let last = song.chords.partition_point(|&(bar, _, _)| bar < end);
    let events = &song.chords[first..last];
    if lines.is_empty() {
        // Keep each bar together when wrapping instrumental passages.
        let mut bars = Vec::new();
        for bar in start..end {
            let a = events.partition_point(|&(b, k, _)| (b, k) <= (bar, 1)) - 1;
            let z = events.partition_point(|&(b, _, _)| b <= bar);
            let names: Vec<_> = events[a..z]
                .iter()
                .map(|(_, _, name)| guitar.chord(name).0)
                .collect();
            bars.push(Token {
                word: "",
                chords: vec![format!("│  {}", names.join("  "))],
            });
        }
        return vec![bars];
    }
    let mut rows: Vec<Vec<_>> = lines
        .iter()
        .map(|line| {
            let mut row: Vec<_> = line
                .words
                .iter()
                .map(|w| Token {
                    word: w,
                    chords: vec![],
                })
                .collect();
            row.push(Token::default());
            row
        })
        .collect();
    for (bar, beat, name) in events {
        let t = if *bar < start {
            song.bar(start - 1)
        } else {
            song.grid[(bar - 1) * song.beats_per_bar + beat - 1]
        };
        // Prefer a line spanning the change. Break ties in favor of a nearby onset.
        let (idx, line) = lines
            .iter()
            .enumerate()
            .min_by_key(|(_, l)| {
                let distance = (l.times[0] - t).max(t - l.end()).max(0.);
                ((distance + 0.09 * (l.times[0] - t).abs()) * 1000.) as u64
            })
            .unwrap();
        let slot = if t > line.end() + 0.23 {
            line.words.len()
        } else {
            (0..line.words.len())
                .min_by_key(|&k| ((line.times[k] - t).abs() * 1000.) as u64)
                .unwrap()
        };
        rows[idx][slot].chords.push(guitar.chord(name).0.to_owned());
    }
    rows
}

#[derive(Default)]
pub struct Row {
    pub items: Vec<Item>,
    pub height: f32,
}

// Line heights as multiples of the font size.
pub struct Spacing {
    pub chords: f32,
    pub words: f32,
    // Below a row of chords without words.
    pub bars: f32,
}

const SPACING: Spacing = Spacing {
    chords: 1.1,
    words: 1.6,
    bars: 0.52,
};

// The lines of each section, including short pickups into it.
pub fn lines_by_section(song: &Song) -> Vec<Vec<&Line>> {
    let mut sections = vec![vec![]; song.sections.len()];
    let mut section = 0;
    for line in &song.lyrics {
        let pickup = ((line.end() - line.times[0]) * 0.47).min(1.35);
        section = section.max(song.section(line.times[0] + pickup));
        sections[section].push(line);
    }
    sections
}

pub fn measure(p: &Painter, text: &str, size: f32) -> f32 {
    p.layout_no_wrap(text.to_owned(), FontId::proportional(size), WHITE)
        .size()
        .x
}

// `measure` gives the width of a text at a font size.
pub fn wrap(
    measure: &impl Fn(&str, f32) -> f32,
    spacing: &Spacing,
    tokens: Vec<Token>,
    font: f32,
    width: f32,
    rows: &mut Vec<Row>,
) {
    let mut row = Row::default();
    let mut x = 0f32;
    let mut right = 0f32;
    let mut flush = |row: &mut Row| {
        if row.items.is_empty() {
            return;
        }
        let chords = row.items.iter().any(|item| item.color == MINT);
        let words = row.items.iter().any(|item| item.color == WHITE);
        let offset = if chords { font * spacing.chords } else { 0. };
        for item in &mut row.items {
            if item.color == WHITE {
                item.pos.y += offset;
            }
        }
        row.height = offset
            + if words {
                font * spacing.words
            } else {
                font * spacing.bars
            };
        rows.push(std::mem::take(row));
    };
    for token in tokens {
        // Long instrumental runs between two lyric lines can wrap independently.
        for i in 0..token.chords.len().max(1) {
            let word = if i == 0 { token.word } else { "" };
            let chord = token.chords.get(i).map_or("", String::as_str);
            let mut word_width = measure(word, font);
            let chord_width = measure(chord, font * 0.91);
            if !chord.is_empty() {
                x = x.max(right);
            }
            if x + word_width.max(chord_width) > width {
                flush(&mut row);
                x = 0.;
                right = 0.;
            }
            if !chord.is_empty() {
                row.items.push(Item {
                    pos: pos2(x, 0.),
                    text: chord.into(),
                    size: font * 0.91 * (width / chord_width).min(1.),
                    color: MINT,
                });
                right = x + chord_width + font * 0.7;
            }
            if !word.is_empty() {
                let size = font * (width / word_width).min(1.);
                row.items.push(Item {
                    pos: pos2(x, 0.),
                    text: word.into(),
                    size,
                    color: WHITE,
                });
                word_width += font * 0.26;
                x += word_width;
            }
        }
    }
    flush(&mut row);
}

impl SheetLayout {
    fn new(p: &Painter, key: LayoutKey, song: &Song, guitar: &Guitar) -> Self {
        let stride = (key.viewport.y - 10.).max(1.);
        let font = key.font;
        let cols = key.columns;
        let gap = 40.;
        let width = ((key.viewport.x - 64. + gap) / cols as f32 - gap).clamp(1., font * 34.);
        let span = (width + gap) * cols as f32 - gap;
        let left = (key.viewport.x - span) * 0.5;
        let mut layout = Self {
            key,
            pages: 1,
            stride,
            items: vec![],
            diagrams: vec![],
            rules: vec![],
        };
        let header = layout.header(p, song, guitar, left, span);
        let mut col = 0;
        let mut y = header;
        for (i, lines) in lines_by_section(song).iter().enumerate() {
            let mut rows = Vec::new();
            for tokens in section_lines(song, guitar, i, lines) {
                let measure = |text: &str, size| measure(p, text, size);
                wrap(&measure, &SPACING, tokens, font, width, &mut rows);
            }
            let heading = font * 1.4;
            let total = heading + rows.iter().map(|r| r.height).sum::<f32>();
            for (k, row) in rows.into_iter().enumerate() {
                let top = if layout.pages == 1 { header } else { 12. };
                let keep = k == 0 && total <= stride - top && y + total > stride;
                let advance = keep || y + row.height + if k == 0 { heading } else { 0. } > stride;
                if advance {
                    col += 1;
                    if col == cols {
                        col = 0;
                        layout.pages += 1;
                        let edge = (layout.pages - 1) as f32 * stride;
                        layout
                            .rules
                            .push((pos2(left, edge), pos2(left + span, edge)));
                    }
                    y = if layout.pages == 1 { header } else { 12. };
                }
                let x = left + col as f32 * (width + gap);
                let page_y = (layout.pages - 1) as f32 * stride;
                if k == 0 || advance {
                    let mut name = song.sections[i].1.to_uppercase();
                    if k > 0 {
                        name.push_str("  ·  CONT.");
                    }
                    let size = font * 0.75;
                    let w = measure(p, &name, size);
                    layout.items.push(Item {
                        pos: pos2(x, page_y + y),
                        text: name,
                        size: size * (width / w).min(1.),
                        color: GOLD,
                    });
                    if w + 24. < width {
                        let line_y = page_y + y + size * 0.65;
                        layout
                            .rules
                            .push((pos2(x + w + 14., line_y), pos2(x + width, line_y)));
                    }
                    y += heading;
                }
                for mut item in row.items {
                    item.pos += vec2(x, page_y + y);
                    layout.items.push(item);
                }
                y += row.height;
            }
            y += font * 0.85;
        }
        layout
    }

    fn header(&mut self, p: &Painter, song: &Song, guitar: &Guitar, left: f32, width: f32) -> f32 {
        let mut info = format!(
            "{}    ·    {} major    ·    {}/{}",
            song.artist, guitar.sounding_key, song.beats_per_bar, song.beat_unit
        );
        if guitar.capo > 0 {
            info.push_str(&format!(
                "    ·    Capo {}  ·  {} shapes",
                guitar.capo, guitar.shape_key
            ));
        }
        let mut shapes = Vec::new();
        if self.key.diagrams {
            for (_, _, name) in &song.chords {
                let (label, shape) = guitar.chord(name);
                if let Some(shape) = shape
                    && shape != "xxxxxx"
                    && !shapes.contains(&(label, shape))
                {
                    shapes.push((label, shape));
                }
            }
        }
        let title_w = measure(p, &song.title, 32.);
        let info_w = measure(p, &info, 16.);
        let fit = ((width / 78.).floor() as usize).max(1);
        let inline = width - title_w.max(info_w) - 24. >= shapes.len() as f32 * 78.;
        self.items.push(Item {
            pos: pos2(left, 9.),
            text: song.title.clone(),
            size: 32. * (width / title_w).min(1.),
            color: WHITE,
        });
        self.items.push(Item {
            pos: pos2(left, 53.),
            text: info,
            size: 16. * (width / info_w).min(1.),
            color: GREY,
        });
        let start = if inline {
            left + width - shapes.len() as f32 * 78.
        } else {
            left
        };
        let mut bottom = 86f32;
        for (i, (label, shape)) in shapes.into_iter().enumerate() {
            let x = start + (i % fit) as f32 * 78. + 39.;
            let y = if inline {
                3.
            } else {
                82. + (i / fit) as f32 * 90.
            };
            let w = measure(p, label, 15.);
            self.items.push(Item {
                pos: pos2(x - w.min(76.) / 2., y),
                text: label.into(),
                size: 15. * (76. / w).min(1.),
                color: MINT,
            });
            self.diagrams.push((pos2(x, y + 48.), shape.into()));
            bottom = bottom.max(y + 88.);
        }
        self.rules
            .push((pos2(left, bottom), pos2(left + width, bottom)));
        bottom + 16.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pickup_keeps_its_words_before_the_downbeat_and_uses_capo_shapes() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        let guitar = Guitar::new(&song, 2, 0);
        let line = Line {
            words: vec!["before".into(), "on".into(), "after".into()],
            times: vec![
                song.bar(4) - 0.4,
                song.bar(4),
                song.bar(4) + 0.3,
                song.bar(4) + 0.5,
            ],
            lane: 0,
        };
        let rows = section_lines(&song, &guitar, 1, &[&line]);
        assert!(rows[0][0].chords.is_empty());
        assert_eq!(rows[0][1].chords, ["F"]);
    }

    #[test]
    fn reflow_preserves_all_words_in_reading_order() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        let guitar = Guitar::new(&song, 0, 0);
        let ctx = Context::default();
        crate::view::setup(&ctx);
        ctx.run_ui(RawInput::default(), |ui| {
            for (font, columns) in [(21., 2), (37.8, 3), (12.6, 1)] {
                let key = LayoutKey {
                    song: 0,
                    capo: 0,
                    semitones: 0,
                    viewport: vec2(936., 610.),
                    scale: 1.,
                    font,
                    columns,
                    diagrams: true,
                };
                let layout = SheetLayout::new(ui.painter(), key, &song, &guitar);
                let words = layout
                    .items
                    .iter()
                    .filter(|item| item.color == WHITE)
                    .skip(1)
                    .map(|item| &item.text);
                assert!(words.eq(song.lyrics.iter().flat_map(|line| &line.words)));
                for item in &layout.items {
                    assert!(
                        item.pos.x >= 0.
                            && item.pos.x + measure(ui.painter(), &item.text, item.size) <= 936.
                    );
                    assert!(
                        item.pos.y % layout.stride + item.size <= layout.stride,
                        "{}",
                        item.text
                    );
                }
            }
        })
        .textures_delta
        .clear();
    }
}
