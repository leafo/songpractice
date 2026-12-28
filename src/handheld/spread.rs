// The chord sheet across both screens. It reads down the columns of the top screen, then
// the bottom one, at the largest size that fits the whole song.
use crate::{
    guitar::Guitar,
    sheet::{Item, Row, Spacing, Token, lines_by_section, measure, section_lines, wrap},
    song::Song,
    view::{GOLD, GREY, GRID, WHITE},
};
use egui::*;
use std::{cell::RefCell, collections::HashMap};

pub const SCREEN: Vec2 = vec2(1024., 768.);
const MARGIN: Vec2 = vec2(20., 14.);
const GAP: f32 = 30.;
const TITLE: f32 = 38.;
const MAX_COLUMNS: usize = 4;
const SPACING: Spacing = Spacing {
    chords: 0.98,
    words: 1.22,
    bars: 0.25,
};
const HEADING: f32 = 1.12;
const SECTION_GAP: f32 = 0.35;
// Longer songs start at the smallest size and continue on more pages.
const SMALLEST: f32 = 14.;
const LARGEST: f32 = 48.;
// Each zoom step makes the text a tenth larger.
const ZOOM: f32 = 1.1;

struct Block<'a> {
    name: &'a str,
    lines: Vec<Vec<Token<'a>>>,
}

#[derive(Clone, Copy)]
struct Plan {
    font: f32,
    columns: usize,
    // Start a section in the next column instead of splitting it.
    whole: bool,
}

impl Plan {
    fn width(self) -> f32 {
        let gaps = GAP * (self.columns - 1) as f32;
        (SCREEN.x - 2. * MARGIN.x - gaps) / self.columns as f32
    }

    // Also returns the fraction of lyric lines that need two rows, or none if any needs
    // more or a word is too wide.
    fn wrap(
        self,
        blocks: &[Block],
        width_of: &impl Fn(&str, f32) -> f32,
    ) -> (Vec<Vec<Row>>, Option<f32>) {
        let width = self.width();
        let (mut lines, mut wrapped, mut good) = (0, 0, true);
        let sections = blocks
            .iter()
            .map(|block| {
                let mut rows = Vec::new();
                for tokens in &block.lines {
                    let words = tokens.iter().any(|t| !t.word.is_empty());
                    good &= tokens.iter().all(|t| width_of(t.word, self.font) <= width);
                    let before = rows.len();
                    wrap(
                        width_of,
                        &SPACING,
                        tokens.clone(),
                        self.font,
                        width,
                        &mut rows,
                    );
                    if words {
                        lines += 1;
                        wrapped += usize::from(rows.len() - before > 1);
                        good &= rows.len() - before <= 2;
                    }
                }
                rows
            })
            .collect();
        (sections, good.then(|| wrapped as f32 / lines.max(1) as f32))
    }

    // Where each section and row starts, as its column in reading order and its height
    // in that column.
    fn place(self, sections: &[Vec<Row>]) -> (Vec<Vec<(usize, f32)>>, usize) {
        let bottom = SCREEN.y - MARGIN.y + 0.01;
        let heading = HEADING * self.font;
        let (mut column, mut y) = (0, MARGIN.y + TITLE);
        let places = sections
            .iter()
            .map(|rows| {
                let total = heading + rows.iter().map(|r| r.height).sum::<f32>();
                if self.whole && y + total > bottom && total <= SCREEN.y - 2. * MARGIN.y {
                    column += 1;
                    y = MARGIN.y;
                }
                let mut places = Vec::with_capacity(rows.len());
                for (i, row) in rows.iter().enumerate() {
                    let above = if i == 0 { heading } else { 0. };
                    if y + above + row.height > bottom {
                        column += 1;
                        y = MARGIN.y;
                    }
                    places.push((column, y));
                    y += above + row.height;
                }
                y += SECTION_GAP * self.font;
                places
            })
            .collect();
        (places, column + 1)
    }

    fn fits(self, blocks: &[Block], width_of: &impl Fn(&str, f32) -> f32) -> bool {
        let (sections, wrapped) = self.wrap(blocks, width_of);
        wrapped.is_some_and(|share| share <= 0.1) && self.place(&sections).1 <= 2 * self.columns
    }
}

fn largest(blocks: &[Block], whole: bool, width_of: &impl Fn(&str, f32) -> f32) -> Option<Plan> {
    let plans = (1..=MAX_COLUMNS).filter_map(|columns| {
        let plan = |font| Plan {
            font,
            columns,
            whole,
        };
        if !plan(SMALLEST).fits(blocks, width_of) {
            return None;
        }
        let (mut low, mut high) = (SMALLEST, LARGEST);
        while high - low > 0.25 {
            let middle = (low + high) / 2.;
            if plan(middle).fits(blocks, width_of) {
                low = middle;
            } else {
                high = middle;
            }
        }
        Some(plan(low))
    });
    plans.max_by(|a, b| a.font.total_cmp(&b.font))
}

fn choose(blocks: &[Block], zoom: usize, width_of: &impl Fn(&str, f32) -> f32) -> Plan {
    let whole = largest(blocks, true, width_of);
    let split = largest(blocks, false, width_of);
    // Splitting a section has to be worth it.
    let fit = match (whole, split) {
        (Some(whole), Some(split)) if whole.font < 0.92 * split.font => Some(split),
        (whole, split) => whole.or(split),
    };
    if let Some(plan) = fit
        && zoom == 0
    {
        return plan;
    }
    let font = fit.map_or(SMALLEST, |plan| plan.font) * ZOOM.powi(zoom as i32);
    let plan = |columns| Plan {
        font: font.min(LARGEST),
        columns,
        whole: true,
    };
    (1..=MAX_COLUMNS)
        .rev()
        .map(plan)
        .find(|plan| {
            let wrapped = plan.wrap(blocks, width_of).1;
            wrapped.is_some_and(|share| share <= 0.35)
        })
        .unwrap_or(plan(1))
}

#[derive(Clone, Copy, PartialEq)]
pub struct Key {
    pub song: usize,
    pub capo: usize,
    pub semitones: i8,
    pub zoom: usize,
}

pub struct Spread {
    pub key: Key,
    // Each page fills both screens.
    pub pages: usize,
    // Whether the text can still get larger.
    pub can_grow: bool,
    columns: usize,
    // The top and bottom screens of each page in turn.
    screens: Vec<Vec<Item>>,
}

impl Spread {
    pub fn new(p: &Painter, key: Key, song: &Song, guitar: &Guitar) -> Self {
        // Widths grow in proportion to the font size, so measure each text only once.
        const SIZE: f32 = 40.;
        let widths = RefCell::new(HashMap::<String, f32>::new());
        let width_of = |text: &str, size: f32| {
            if text.is_empty() {
                return 0.;
            }
            let mut widths = widths.borrow_mut();
            let width = widths.get(text).copied().unwrap_or_else(|| {
                let width = measure(p, text, SIZE);
                widths.insert(text.to_owned(), width);
                width
            });
            width * size / SIZE
        };
        let blocks: Vec<_> = lines_by_section(song)
            .iter()
            .enumerate()
            .map(|(i, lines)| Block {
                name: &song.sections[i].1,
                lines: section_lines(song, guitar, i, lines),
            })
            .collect();
        let plan = choose(&blocks, key.zoom, &width_of);
        let (sections, _) = plan.wrap(&blocks, &width_of);
        let (places, used) = plan.place(&sections);
        let pages = used.div_ceil(2 * plan.columns);
        let mut screens: Vec<Vec<Item>> = (0..2 * pages).map(|_| vec![]).collect();
        let font = plan.font;
        let left = |column: usize| MARGIN.x + (column % plan.columns) as f32 * (plan.width() + GAP);

        let title = 26. * (plan.width() * 0.62 / width_of(&song.title, 26.)).min(1.);
        let info_x = left(0) + width_of(&song.title, title) + 14.;
        let room = left(0) + plan.width() - info_x;
        let (long, short) = if guitar.capo == 0 {
            (
                format!("{} major, no capo", guitar.sounding_key),
                guitar.sounding_key.clone(),
            )
        } else {
            let capo = format!("Capo {}", guitar.capo);
            (format!("{capo}, {} shapes", guitar.shape_key), capo)
        };
        let info = if width_of(&long, 15.) <= room {
            long
        } else {
            short
        };
        for (x, text, size, color) in [
            (left(0), song.title.clone(), title, WHITE),
            (
                info_x,
                info.clone(),
                20. * (room / width_of(&info, 20.)).min(1.),
                GREY,
            ),
        ] {
            screens[0].push(Item {
                pos: pos2(x, MARGIN.y + 15. - size * 0.6),
                text,
                size,
                color,
            });
        }
        for ((block, rows), places) in blocks.iter().zip(sections).zip(places) {
            for (i, (row, (column, mut y))) in rows.into_iter().zip(places).enumerate() {
                let screen = &mut screens[column / plan.columns];
                if i == 0 {
                    let size = font * 0.8;
                    screen.push(Item {
                        pos: pos2(left(column), y + font * 0.12),
                        text: block.name.to_owned(),
                        size: size * (plan.width() / width_of(block.name, size)).min(1.),
                        color: GOLD,
                    });
                    y += HEADING * font;
                }
                for mut item in row.items {
                    item.pos += vec2(left(column), y);
                    screen.push(item);
                }
            }
        }
        Self {
            key,
            pages,
            can_grow: font < LARGEST,
            columns: plan.columns,
            screens,
        }
    }

    // Screen 0 is the top of the first page, and 1 is the bottom.
    pub fn draw(&self, p: &Painter, screen: usize) {
        for item in &self.screens[screen] {
            let font = FontId::proportional(item.size);
            p.text(item.pos, Align2::LEFT_TOP, &item.text, font, item.color);
        }
        for i in 1..self.columns {
            let x = SCREEN.x * i as f32 / self.columns as f32;
            p.vline(x, MARGIN.y..=SCREEN.y - MARGIN.y, Stroke::new(2., GRID));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::song::Line;

    fn with_painter(test: impl Fn(&Painter)) {
        let ctx = Context::default();
        crate::view::setup(&ctx);
        ctx.run_ui(RawInput::default(), |ui| test(ui.painter()))
            .textures_delta
            .clear();
    }

    fn key(zoom: usize) -> Key {
        Key {
            song: 0,
            capo: 0,
            semitones: 0,
            zoom,
        }
    }

    #[test]
    fn whole_song_fits_both_screens_in_order_and_zoom_adds_pages() {
        let song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        let guitar = Guitar::new(&song, 0, 0);
        with_painter(|p| {
            for zoom in [0, 3, 20] {
                let spread = Spread::new(p, key(zoom), &song, &guitar);
                assert_eq!(spread.pages == 1, zoom == 0, "zoom {zoom}");
                assert_eq!(spread.screens.len(), 2 * spread.pages);
                let items = || spread.screens.iter().flatten();
                let words = items().filter(|item| item.color == WHITE).skip(1);
                assert!(
                    words
                        .map(|item| &item.text)
                        .eq(song.lyrics.iter().flat_map(|line| &line.words))
                );
                for item in items() {
                    let right = item.pos.x + measure(p, &item.text, item.size);
                    assert!(item.pos.x >= 0. && right <= SCREEN.x, "{}", item.text);
                    assert!(item.pos.y >= 0. && item.pos.y + item.size <= SCREEN.y);
                }
            }
            assert!(!Spread::new(p, key(20), &song, &guitar).can_grow);
        });
    }

    #[test]
    fn a_very_long_song_uses_the_smallest_text_and_more_pages() {
        let mut song = Song::load("sample_songs/old-dan-tucker.json".as_ref()).unwrap();
        let lines = std::mem::take(&mut song.lyrics);
        for line in lines {
            for _ in 0..12 {
                song.lyrics.push(Line {
                    words: line.words.clone(),
                    times: line.times.clone(),
                    lane: line.lane,
                });
            }
        }
        let guitar = Guitar::new(&song, 0, 0);
        with_painter(|p| {
            let spread = Spread::new(p, key(0), &song, &guitar);
            assert!(spread.pages > 1);
            let smallest = spread.screens.iter().flatten();
            assert!(smallest.map(|i| i.size).fold(99., f32::min) >= SMALLEST * 0.7);
        });
    }
}
