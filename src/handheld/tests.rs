use super::*;
use crate::{audio::Audio, library::Library, song::Song};
use std::path::Path;

struct Screens {
    handheld: Handheld,
    top: Context,
    bottom: Context,
}

type Texts = Vec<(String, Rect)>;

impl Screens {
    fn new() -> Self {
        let context = || {
            let ctx = Context::default();
            view::setup(&ctx);
            ctx
        };
        let (top, bottom) = (context(), context());
        let library = Library::Directory("sample_songs".into());
        let mut handheld = Handheld::new(Window::new(&top, library, false));
        let app = handheld.window.app().unwrap();
        app.audio = Audio::disconnected();
        app.settings = Default::default();
        handheld.battery = Battery::default();
        let mut screens = Self {
            handheld,
            top,
            bottom,
        };
        screens.draw(vec![]);
        screens
    }

    fn app(&mut self) -> &mut App {
        self.handheld.window.app().unwrap()
    }

    fn frame(ctx: &Context, events: Vec<Event>, show: impl FnMut(&mut Ui)) -> Texts {
        let size = spread::SCREEN / ctx.zoom_factor();
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(input, show);
        output.textures_delta.clear();
        let texts = output.shapes.into_iter().filter_map(|s| match s.shape {
            Shape::Text(t) if s.clip_rect.intersects(t.visual_bounding_rect()) => {
                Some((t.galley.text().to_owned(), t.visual_bounding_rect()))
            }
            _ => None,
        });
        texts.collect()
    }

    // The texts on the top and bottom screens. A frame that asks for another gets it.
    fn draw(&mut self, events: Vec<Event>) -> (Texts, Texts) {
        let handheld = &mut self.handheld;
        handheld.update(&self.top, None, false);
        let mut bottom = Self::frame(&self.bottom, events, |ui| handheld.bottom(ui));
        if self.bottom.has_requested_repaint() {
            bottom = Self::frame(&self.bottom, vec![], |ui| handheld.bottom(ui));
        }
        (
            Self::frame(&self.top, vec![], |ui| handheld.top(ui)),
            bottom,
        )
    }

    fn press(&mut self, presses: &[Press]) {
        for &press in presses {
            self.handheld.press(press, &self.bottom);
            self.draw(vec![]);
        }
    }

    fn touch(&mut self, text: &str) {
        let (_, shown) = self.draw(vec![]);
        let found = shown.iter().find(|(t, _)| t == text);
        let pos = found
            .unwrap_or_else(|| panic!("{text} in {shown:?}"))
            .1
            .center();
        self.touch_at(pos);
    }

    fn touch_at(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            let button = Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            self.draw(vec![Event::PointerMoved(pos), button]);
        }
        self.draw(vec![Event::PointerGone]);
    }
}

#[test]
fn buttons_control_playback_speed_and_position() {
    let mut screens = Screens::new();
    let s = screens.app().songs[0].clone();
    screens.press(&[Press::A]);
    assert!(screens.app().playing);
    screens.press(&[Press::A]);
    assert!(!screens.app().playing);
    screens.press(&[Press::Down, Press::Down, Press::Up]);
    assert_eq!(screens.app().speed, 95);
    screens.press(&[Press::Right, Press::Right, Press::Left]);
    assert_eq!(screens.app().clock.t, s.bar(1));
    screens.press(&[Press::R1, Press::R1]);
    let start = |i: usize| s.bar(s.sections[i].0 - 1);
    assert_eq!(screens.app().clock.t, start(2));
    screens.press(&[Press::L1]);
    assert_eq!(screens.app().clock.t, start(1));
    screens.press(&[Press::Right, Press::L1]);
    assert_eq!(screens.app().clock.t, start(1));
}

#[test]
fn loop_is_the_current_section_until_its_bars_are_chosen() {
    let mut screens = Screens::new();
    let s = screens.app().songs[0].clone();
    screens.press(&[Press::R1, Press::Right, Press::X]);
    let section = toolbar::section_bars(&s, 1);
    let app = screens.app();
    assert!(app.repeat);
    assert_eq!((app.a, app.b), section);
    assert_eq!(app.clock.t, s.bar(section.0 - 1));
    let (top, _) = screens.draw(vec![]);
    let label = format!("Loop {}–{}    Speed 100%", section.0, section.1);
    assert!(top.iter().any(|(text, _)| *text == label));

    screens.press(&[Press::X, Press::R1, Press::L2, Press::Right, Press::R2]);
    let first = s.sections[2].0;
    let app = screens.app();
    assert!(app.repeat);
    assert_eq!((app.a, app.b), (first, first + 1));
    assert_eq!(app.clock.t, s.bar(first));
    // The chosen bars stay when the loop is turned off and on elsewhere.
    screens.press(&[Press::X, Press::R1, Press::X]);
    assert_eq!((screens.app().a, screens.app().b), (first, first + 1));
}

#[test]
fn touches_do_the_same_as_buttons() {
    let mut screens = Screens::new();
    screens.touch("Play");
    assert!(screens.app().playing);
    screens.touch("Pause");
    assert!(!screens.app().playing);
    screens.touch("Metronome");
    assert!(screens.app().mix.metronome.enabled);
    let s = screens.app().songs[0].clone();
    screens.touch("V2");
    let verse = s.sections.iter().find(|x| x.1 == "Verse 2").unwrap();
    assert_eq!(screens.app().clock.t, s.bar(verse.0 - 1));
    screens.touch_at(pos2(512., 232.));
    assert!((screens.app().clock.t - s.duration / 2.).abs() < 0.5);
    screens.touch("Options");
    screens.touch("Synth only");
    assert!(screens.app().mix.chords.enabled && !screens.app().mix.recording.enabled);
    screens.touch("Key");
    screens.touch("A");
    assert_eq!(screens.app().guitars[0].sounding_key, "A");
    let transpose = |screens: &mut Screens| {
        let (_, shown) = screens.draw(vec![]);
        let mut texts = shown.into_iter().map(|(text, _)| text);
        texts.find(|text| text.starts_with("Transpose"))
    };
    let semitones = screens.app().guitars[0].semitones;
    let shown = format!("Transpose {semitones:+}");
    assert_eq!(transpose(&mut screens), Some(shown));
    screens.touch("Reset");
    assert_eq!(screens.app().guitars[0].semitones, 0);
    assert_eq!(transpose(&mut screens), None);
    screens.touch("Options");
    assert_eq!(screens.handheld.page, Page::Player);
}

#[test]
fn options_work_without_touching() {
    let mut screens = Screens::new();
    screens.press(&[Press::Y, Press::Down, Press::Down, Press::A, Press::Left]);
    let chords = screens.app().mix.chords;
    assert_eq!((chords.enabled, chords.volume), (true, 90));
    screens.press(&[Press::R1, Press::Down, Press::Right, Press::A]);
    assert_eq!(screens.app().guitars[0].sounding_key, "F");
    screens.press(&[Press::Down, Press::Down, Press::Right]);
    assert_eq!(screens.app().guitars[0].capo, 1);
    screens.press(&[Press::R1, Press::Right, Press::Down, Press::A]);
    assert_eq!(screens.app().zoom, 1.2);
    assert!(screens.app().aids.visual_metronome);
    screens.press(&[Press::R1, Press::Right]);
    assert_eq!(screens.app().settings.current.audio_delay, 5);
    screens.press(&[Press::R1]);
    assert_eq!(screens.handheld.page, Page::Options(Tab::Sound));
    // Every row can be reached, and the list scrolls to it.
    screens.press(&[Press::Down; 12]);
    for _ in 0..60 {
        screens.draw(vec![]);
    }
    let (_, shown) = screens.draw(vec![]);
    let last = shown.iter().find(|(text, _)| text == "Master").unwrap().1;
    assert!(last.bottom() < 752., "{last:?}");
}

#[test]
fn chord_sheet_uses_both_screens_and_taps_turn_its_pages() {
    let mut screens = Screens::new();
    screens.press(&[Press::Select]);
    let (top, bottom) = screens.draw(vec![]);
    let words = screens.app().songs[0].lyrics.iter().flat_map(|l| &l.words);
    let words = words.count();
    // Words, chords, headings and the title, without any page number.
    assert!(top.len() > 50 && bottom.len() > 50 && top.len() + bottom.len() > words);
    assert!(!bottom.iter().any(|(text, _)| text.starts_with("Page")));
    screens.press(&[Press::A]);
    assert!(screens.app().playing && screens.handheld.page == Page::Sheet);
    screens.press(&[Press::StickUp; 4]);
    screens.press(&[Press::StickRight]);
    let (_, bottom) = screens.draw(vec![]);
    assert!(bottom.iter().any(|(text, _)| text.starts_with("Page 2 of")));
    screens.touch_at(pos2(200., 400.));
    assert_eq!(screens.handheld.sheet_page, 0);
    screens.touch_at(pos2(800., 400.));
    assert_eq!(screens.handheld.sheet_page, 1);
    screens.press(&[Press::StickDown; 4]);
    screens.touch_at(pos2(800., 400.));
    screens.press(&[Press::B]);
    assert_eq!(screens.handheld.sheet_page, 0);
    assert_eq!(screens.handheld.page, Page::Sheet);
    screens.press(&[Press::Select]);
    assert_eq!(screens.handheld.page, Page::Player);
}

#[test]
fn choosing_a_song_resets_the_loop_and_sheet() {
    let mut screens = Screens::new();
    let load = || Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
    let (song, mut second) = (load(), load());
    second.title = "Another song".into();
    *screens.app() = App::new(vec![song.into(), second.into()]);
    screens.app().audio = Audio::disconnected();
    screens.press(&[Press::L2, Press::R2, Press::B, Press::Down, Press::A]);
    assert_eq!(screens.app().index, 1);
    assert!(!screens.app().repeat && !screens.handheld.loop_chosen);
    let (_, bottom) = screens.draw(vec![]);
    assert!(bottom.iter().any(|(text, _)| text == "Another song"));
}

#[test]
fn dragging_scrolls_the_songs_without_opening_one() {
    let mut screens = Screens::new();
    let load = |_| Song::load(Path::new("sample_songs/old-dan-tucker.json")).unwrap();
    *screens.app() = App::new((0..12).map(load).map(Into::into).collect());
    screens.app().audio = Audio::disconnected();
    screens.press(&[Press::B]);
    let mut touch = |y, phase| {
        let pos = pos2(500., y);
        let mut events = vec![
            Event::Touch {
                device_id: TouchDeviceId(1),
                id: TouchId(1),
                phase,
                pos,
                force: None,
            },
            Event::PointerMoved(pos),
        ];
        if phase != TouchPhase::Move {
            events.push(Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed: phase == TouchPhase::Start,
                modifiers: Modifiers::NONE,
            });
        }
        let (_, bottom) = screens.draw(events);
        let first = bottom.iter().find(|(text, _)| text == "Old Dan Tucker");
        first.unwrap().1.top()
    };
    let before = touch(650., TouchPhase::Start);
    for i in 1..=10 {
        touch(650. - 30. * i as f32, TouchPhase::Move);
    }
    let after = touch(350., TouchPhase::End);
    assert!(after != before, "{before} {after}");
    assert_eq!(screens.handheld.page, Page::Songs);
}

#[test]
fn sliding_from_the_percentage_sets_the_volume() {
    let mut screens = Screens::new();
    screens.handheld.open(Page::Options(Tab::Sound));
    let percentage = |screens: &mut Screens| {
        let (_, shown) = screens.draw(vec![]);
        let mut all = shown.iter().filter(|(text, _)| text.ends_with('%'));
        // The second is the synth chords, which are off.
        all.nth(1).unwrap().1.center()
    };
    // Extra frames, for egui to know the size of the list.
    percentage(&mut screens);
    let start = percentage(&mut screens);
    let finger = |screens: &mut Screens, moves: &[Vec2]| {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        screens.draw(vec![Event::PointerMoved(start), button(start, true)]);
        for &by in moves {
            screens.draw(vec![Event::PointerMoved(start + by)]);
        }
        let end = start + *moves.last().unwrap();
        screens.draw(vec![button(end, false), Event::PointerGone]);
        let chords = screens.app().mix.chords;
        (chords.enabled, chords.volume)
    };
    // A tap, and a slide up or down that goes sideways later.
    assert_eq!(finger(&mut screens, &[vec2(3., 2.)]), (false, 100));
    assert_eq!(percentage(&mut screens).y, start.y);
    let scroll = [vec2(0., -20.), vec2(0., -60.), vec2(-150., -60.)];
    assert_eq!(finger(&mut screens, &scroll), (false, 100));
    assert!(percentage(&mut screens).y < start.y);
    finger(&mut screens, &[vec2(0., 20.), vec2(0., 300.)]);
    assert_eq!(percentage(&mut screens).y, start.y);

    // The slide goes on outside the percentage, and doesn't scroll.
    let left = [vec2(-12., 0.), vec2(-100., -20.), vec2(-190., -60.)];
    assert_eq!(finger(&mut screens, &left), (true, 40));
    assert_eq!(percentage(&mut screens).y, start.y);
    assert_eq!(finger(&mut screens, &[vec2(40., 0.)]), (true, 50));
    assert_eq!(finger(&mut screens, &[vec2(-400., 0.)]), (true, 0));
    assert_eq!(finger(&mut screens, &[vec2(400., 0.)]), (true, 100));
}

#[test]
fn tuner_opens_from_the_options_and_follows_the_strings() {
    let mut screens = Screens::new();
    screens.press(&[Press::A, Press::Y]);
    assert!(screens.app().playing);
    screens.touch("Tuner");
    assert_eq!(screens.handheld.page, Page::Tuner);
    assert!(!screens.app().playing);
    // A and X are for the tuner here.
    screens.press(&[Press::A, Press::X]);
    assert!(!screens.app().playing && !screens.app().repeat);
    screens.handheld.bottom_changed();
    screens.handheld.tuner.as_mut().unwrap().hear(109.4, 12);
    assert!(screens.handheld.bottom_changed());
    let (top, _) = screens.draw(vec![]);
    let shows = |text: &str| top.iter().any(|(t, _)| t == text);
    assert!(shows("A") && shows("-9 cents"), "{top:?}");
    let chosen = |screens: &Screens| screens.handheld.tuner.as_ref().unwrap().chosen;
    screens.press(&[Press::Right]);
    assert_eq!(chosen(&screens), Some(2));
    screens.touch("G");
    assert_eq!(chosen(&screens), Some(3));
    screens.touch("Auto");
    assert_eq!(chosen(&screens), None);
    screens.press(&[Press::B]);
    assert_eq!(screens.handheld.page, Page::Player);
    assert!(screens.handheld.tuner.is_none());
    screens.press(&[Press::Y, Press::X]);
    assert_eq!(screens.handheld.page, Page::Tuner);
}

#[test]
fn screens_go_off_when_nothing_happens() {
    let mut screens = Screens::new();
    let start = Instant::now();
    let at = |seconds| start + Duration::from_secs(seconds);
    let handheld = &mut screens.handheld;
    assert_eq!(handheld.rest_in(true, at(0)), REST);
    assert_eq!(handheld.rest_in(false, at(90)), Duration::from_secs(30));
    assert_eq!(handheld.rest_in(false, at(120)), Duration::ZERO);
    // Playing keeps them on, and the time starts when it ends.
    handheld.press_player(Press::A);
    assert_eq!(handheld.rest_in(false, at(1000)), REST);
    handheld.press_player(Press::A);
    assert_eq!(handheld.rest_in(false, at(1060)), Duration::from_secs(60));
    handheld.open(Page::Sheet);
    assert_eq!(handheld.rest_in(false, at(1060)), Duration::from_secs(540));

    // The tuner stops listening while the screens are off.
    handheld.open(Page::Tuner);
    handheld.tuner.as_mut().unwrap().hear(110., 12);
    assert_eq!(handheld.rest_in(false, at(2000)), REST);
    handheld.rest();
    assert!(handheld.resting() && handheld.tuner.is_none());
    handheld.wake(at(3000));
    assert!(!handheld.resting() && handheld.tuner.is_some());
    assert_eq!(handheld.rest_in(false, at(3000)), REST);
}

#[test]
fn quitting_asks_first_on_every_page() {
    let mut screens = Screens::new();
    for page in [
        Page::Player,
        Page::Songs,
        Page::Options(Tab::Key),
        Page::Sheet,
        Page::Tuner,
    ] {
        screens.handheld.open(page);
        screens.press(&[Press::Start]);
        let (_, bottom) = screens.draw(vec![]);
        assert!(bottom.iter().any(|(text, _)| text == "Quit?"));
        // The page below the question doesn't react.
        screens.press(&[Press::X, Press::Right, Press::Select]);
        screens.touch_at(pos2(512., 200.));
        screens.touch_at(pos2(512., 60.));
        assert_eq!(screens.handheld.page, page);
        assert_eq!(screens.app().clock.t, 0.);
        assert!(!screens.app().repeat);
        screens.press(&[if page == Page::Songs {
            Press::Start
        } else {
            Press::B
        }]);
        assert!(!screens.handheld.asking && !screens.handheld.quit);
        assert_eq!(screens.handheld.page, page);
    }
    screens.handheld.open(Page::Options(Tab::View));
    screens.touch("Quit");
    assert!(screens.handheld.asking && !screens.handheld.quit);
    screens.touch("Cancel");
    assert!(!screens.handheld.asking);
    screens.press(&[Press::Start, Press::A]);
    assert!(screens.handheld.quit && !screens.app().playing);
}

#[test]
fn header_texts_stay_apart() {
    let mut screens = Screens::new();
    let app = screens.app();
    let song = app.songs[0].clone();
    app.guitars[0] = crate::guitar::Guitar::new(&song, 10, 0);
    (app.a, app.b, app.repeat) = (80, song.bars(), true);
    app.seek(song.bar(song.bars() - 1));
    let (top, _) = screens.draw(vec![]);
    let mut header: Vec<_> = top.iter().filter(|(_, r)| r.center().y < 45.).collect();
    header.sort_by(|a, b| a.1.left().total_cmp(&b.1.left()));
    assert_eq!(header.len(), 3, "{header:?}");
    for pair in header.windows(2) {
        assert!(pair[0].1.right() + 10. < pair[1].1.left(), "{header:?}");
    }
}

#[test]
fn errors_cover_the_bottom_row_until_dismissed() {
    let mut screens = Screens::new();
    screens.app().error = "Could not open the speakers".into();
    screens.touch("Could not open the speakers\nTouch to dismiss");
    assert!(screens.app().error.is_empty());
    assert!(!screens.app().mix.metronome.enabled);
    screens.app().error = "Again".into();
    screens.press(&[Press::B]);
    assert!(screens.app().error.is_empty());
    assert_eq!(screens.handheld.page, Page::Player);
}

#[test]
fn calibration_runs_on_the_bottom_screen() {
    let mut screens = Screens::new();
    screens.press(&[Press::L1, Press::Y, Press::L1, Press::Down, Press::A]);
    assert!(screens.app().calibration.is_some());
    screens.app().clock.t = 1.;
    screens.press(&[Press::A]);
    screens.draw(vec![]);
    let (top, bottom) = screens.draw(vec![]);
    assert!(top[0].0.starts_with("Calibrating"));
    assert!(bottom.iter().any(|(text, _)| text.starts_with("1 / ")));
    let size = spread::SCREEN / 1.3;
    assert!(
        bottom
            .iter()
            .all(|(_, r)| r.bottom() < size.y && r.right() < size.x)
    );
    screens.press(&[Press::B]);
    assert!(screens.app().calibration.is_none());
    let (_, bottom) = screens.draw(vec![]);
    assert!(bottom.iter().any(|(text, _)| text == "Audio delay"));
    assert_eq!(screens.bottom.zoom_factor(), 1.);
}

#[test]
fn texts_stay_on_their_screens() {
    let mut screens = Screens::new();
    let screen = Rect::from_min_size(Pos2::ZERO, spread::SCREEN);
    for page in [
        Page::Player,
        Page::Songs,
        Page::Options(Tab::Sound),
        Page::Options(Tab::Key),
        Page::Options(Tab::View),
        Page::Options(Tab::Delay),
        Page::Sheet,
    ] {
        screens.handheld.open(page);
        screens.draw(vec![]);
        let (_, bottom) = screens.draw(vec![]);
        for (text, r) in bottom {
            assert!(
                r.left() >= 0. && r.right() <= screen.right(),
                "{page:?}: {text}"
            );
        }
    }
}
