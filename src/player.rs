//! One piece: the score, the two practice modes and their results.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Layout, Rect, ScrollArea, Sense, TextureHandle,
    TextureOptions, pos2, vec2,
};

use crate::audio::Audio;
use crate::engrave::{Engraver, Page, Request};
use crate::library::Piece;
use crate::midi::NoteEvent;
use crate::practice::{Press, TempoSession, WaitSession, click_track};
use crate::store::{Mode, Store};
use crate::theme::{self, SPACE, heading, muted};

/// The outermost keys of an 88-key piano double as controls.
const RESTART_KEY: u8 = 21;
const NEXT_KEY: u8 = 108;

const PAGE_WIDTH: f32 = 1200.0;
const PAPER: f32 = 16.0;
/// Room above the paper, so hints and the count-in never cover notes.
const BAND: f32 = 60.0;

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Current,
    Hit,
    Miss,
}

struct Sheet {
    page: Page,
    tiles: Vec<(Rect, TextureHandle)>,
    notes: HashMap<String, TextureHandle>,
}

enum Run {
    Idle,
    Wait(WaitSession),
    Tempo {
        session: TempoSession,
        start: Instant,
        /// Seconds of count-in before `start`.
        count_in: f64,
        current: usize,
        judged: usize,
    },
    Done {
        headline: String,
        detail: String,
    },
}

pub enum Action {
    Library,
    Next,
}

pub struct Player {
    pub piece: Piece,
    sheet: Option<Sheet>,
    error: Option<String>,
    requested: Option<Request>,
    run: Run,
    marks: HashMap<String, Mark>,
    /// Vertical range to bring into view on the next frame.
    scroll_to: Option<(f32, f32)>,
    started: bool,
    wrong_at: Option<Instant>,
}

impl Player {
    pub fn new(piece: Piece) -> Self {
        Self {
            piece,
            sheet: None,
            error: None,
            requested: None,
            run: Run::Idle,
            marks: HashMap::new(),
            scroll_to: None,
            started: false,
            wrong_at: None,
        }
    }

    pub fn ready(&self) -> bool {
        self.sheet.is_some()
    }

    /// The pitches the cursor is waiting on, for tests.
    pub fn wanted(&self) -> Vec<u8> {
        match &self.run {
            Run::Wait(s) => s
                .steps
                .get(s.index)
                .map_or_else(Vec::new, |s| s.pitches.clone()),
            _ => Vec::new(),
        }
    }

    pub fn result(&self) -> Option<&str> {
        match &self.run {
            Run::Done { headline, .. } => Some(headline),
            _ => None,
        }
    }

    fn playing(&self) -> bool {
        match &self.run {
            Run::Tempo { .. } => true,
            Run::Wait(_) => self.started,
            _ => false,
        }
    }

    pub fn engraved(
        &mut self,
        ctx: &egui::Context,
        request: &Request,
        result: Result<Page, String>,
        store: &Store,
        audio: Option<&Audio>,
    ) {
        if self.requested.as_ref() != Some(request) {
            return;
        }
        match result {
            Ok(page) => {
                let tiles = page
                    .tiles
                    .iter()
                    .map(|(rect, image)| {
                        (
                            *rect,
                            ctx.load_texture("page", image.clone(), TextureOptions::LINEAR),
                        )
                    })
                    .collect();
                let first = self.sheet.is_none();
                self.sheet = Some(Sheet {
                    page,
                    tiles,
                    notes: HashMap::new(),
                });
                if first || !matches!(self.run, Run::Done { .. }) {
                    self.reset(store, audio);
                }
            }
            Err(error) => self.error = Some(error),
        }
    }

    /// Back to the start: wait mode listens at once, tempo mode waits to be told.
    fn reset(&mut self, store: &Store, audio: Option<&Audio>) {
        if let Some(audio) = audio {
            audio.stop_clicks();
        }
        self.marks.clear();
        self.started = false;
        self.wrong_at = None;
        self.run = Run::Idle;
        if store.state.settings.mode == Mode::Wait
            && let Some(sheet) = &self.sheet
        {
            let session = WaitSession::new(sheet.page.steps.clone());
            self.run = Run::Wait(session);
            self.follow(0);
        }
    }

    fn start(&mut self, store: &Store, audio: Option<&Audio>) {
        self.reset(store, audio);
        let Some(sheet) = &self.sheet else { return };
        self.scroll_to = Some((0.0, 0.0));
        if store.state.settings.mode == Mode::Wait {
            return;
        }
        let settings = &store.state.settings;
        let (beats, beat_type) = self.piece.meter();
        let (count_in_q, clicks) =
            click_track(&sheet.page.bar_starts, sheet.page.end_q, beats, beat_type);
        let seconds_per_q = 60.0 / f64::from(settings.bpm);
        let session = TempoSession::new(sheet.page.steps.clone(), seconds_per_q);

        let lead = 0.2 - clicks.first().map_or(0.0, |c| c.q * seconds_per_q);
        let start = Instant::now() + Duration::from_secs_f64(lead);
        if let Some(audio) = audio {
            let heard = clicks
                .iter()
                .filter(|c| c.q < 0.0 || settings.metronome)
                .map(|c| {
                    let offset = c.q * seconds_per_q;
                    let at = if offset < 0.0 {
                        start - Duration::from_secs_f64(-offset)
                    } else {
                        start + Duration::from_secs_f64(offset)
                    };
                    (at, c.accent)
                })
                .collect();
            audio.schedule(heard);
        }
        self.run = Run::Tempo {
            session,
            start,
            count_in: count_in_q * seconds_per_q,
            current: 0,
            judged: 0,
        };
        self.follow(0);
    }

    fn stop(&mut self, store: &Store, audio: Option<&Audio>) {
        self.reset(store, audio);
    }

    /// Ends a tempo run, for when something else takes over the screen.
    pub fn halt(&mut self, store: &Store, audio: Option<&Audio>) {
        if matches!(self.run, Run::Tempo { .. }) {
            self.stop(store, audio);
        }
    }

    pub fn toggle(&mut self, store: &Store, audio: Option<&Audio>) {
        if matches!(self.run, Run::Tempo { .. }) {
            self.stop(store, audio);
        } else {
            self.start(store, audio);
        }
    }

    /// Highlights a step and scrolls to its line.
    fn follow(&mut self, index: usize) {
        let Some(sheet) = &self.sheet else { return };
        let steps = match &self.run {
            Run::Wait(s) => &s.steps,
            Run::Tempo { session, .. } => &session.steps,
            _ => return,
        };
        let Some(step) = steps.get(index) else { return };
        for id in &step.ids {
            self.marks.insert(id.clone(), Mark::Current);
        }
        if let Some(sprite) = step.ids.iter().find_map(|id| sheet.page.notes.get(id)) {
            self.scroll_to = Some(sprite.system);
        }
    }

    pub fn note(
        &mut self,
        event: NoteEvent,
        store: &mut Store,
        audio: Option<&Audio>,
    ) -> Option<Action> {
        if event.on && event.pitch == RESTART_KEY {
            self.start(store, audio);
            return None;
        }
        if event.on && event.pitch == NEXT_KEY {
            return Some(Action::Next);
        }
        match &mut self.run {
            Run::Tempo { session, start, .. } if event.on => {
                let seconds = match event.at.checked_duration_since(*start) {
                    Some(after) => after.as_secs_f64(),
                    None => -start.duration_since(event.at).as_secs_f64(),
                };
                session.press(event.pitch, seconds);
            }
            Run::Wait(session) if !event.on => session.release(event.pitch),
            Run::Wait(session) if !session.done() => {
                let index = session.index;
                let outcome = session.press(event.pitch);
                if outcome != Press::Ignored && !self.started {
                    self.started = true;
                    store.mark_started(&self.piece.id);
                }
                if outcome == Press::Wrong {
                    self.wrong_at = Some(Instant::now());
                }
                if outcome != Press::Advance {
                    return None;
                }
                let mark = if session.stumbled(index) {
                    Mark::Miss
                } else {
                    Mark::Hit
                };
                for id in &session.steps[index].ids {
                    self.marks.insert(id.clone(), mark);
                }
                if session.done() {
                    let accuracy = session.accuracy();
                    store.mark_finished(&self.piece.id, accuracy);
                    self.run = Run::Done {
                        headline: format!("{}% clean", (accuracy * 100.0) as u32),
                        detail: format!("Wrong notes: {}", session.wrong),
                    };
                } else {
                    let next = session.index;
                    self.follow(next);
                }
            }
            _ => {}
        }
        None
    }

    /// Advances the tempo cursor. Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context, store: &mut Store) {
        let Run::Tempo {
            session,
            start,
            current,
            judged,
            ..
        } = &mut self.run
        else {
            return;
        };
        ctx.request_repaint();
        let now = Instant::now();
        let seconds = if now >= *start {
            (now - *start).as_secs_f64()
        } else {
            -(*start - now).as_secs_f64()
        };
        if seconds >= 0.0 && !self.started {
            self.started = true;
            store.mark_started(&self.piece.id);
        }

        let mut follow = None;
        while *current + 1 < session.steps.len() && seconds >= session.time_of(*current + 1) {
            *current += 1;
            follow = Some(*current);
            for id in &session.steps[*current].ids {
                self.marks.insert(id.clone(), Mark::Current);
            }
        }
        while *judged < session.steps.len() && seconds > session.time_of(*judged) + session.window {
            let mark = if session.complete(*judged) {
                Mark::Hit
            } else {
                Mark::Miss
            };
            for id in &session.steps[*judged].ids {
                self.marks.insert(id.clone(), mark);
            }
            *judged += 1;
        }

        if seconds > session.end() {
            let r = session.result();
            let mut detail = format!("{} of {} notes · {} extra", r.hit, r.expected, r.extra);
            if r.hit > 0 {
                detail += &match r.offset_ms {
                    -19..=19 => " · on the beat".to_owned(),
                    ms if ms > 0 => format!(" · {ms} ms late on average"),
                    ms => format!(" · {} ms early on average", -ms),
                };
            }
            store.mark_finished(&self.piece.id, r.accuracy);
            self.run = Run::Done {
                headline: format!("{}%", (r.accuracy * 100.0) as u32),
                detail,
            };
        } else if let Some(index) = follow {
            self.follow(index);
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        data: &Path,
        engraver: &Engraver,
        store: &mut Store,
        audio: Option<&Audio>,
    ) -> Option<Action> {
        let mut action = None;
        egui::Panel::top("piece")
            .frame(
                egui::Frame::new()
                    .fill(theme::SURFACE)
                    .inner_margin(egui::Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| action = self.header(ui, store, audio));

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::BACKGROUND))
            .show(ui, |ui| {
                let width =
                    (ui.available_width() - 2.0 * (PAPER + SPACE * 2.0)).clamp(400.0, PAGE_WIDTH);
                let request = Request {
                    path: data
                        .join("library/scores")
                        .join(format!("{}.mxl", self.piece.id)),
                    width: width.round(),
                    zoom: store.state.settings.zoom,
                    pixels_per_point: ui.ctx().pixels_per_point(),
                };
                if !self.playing() && self.requested.as_ref() != Some(&request) {
                    engraver.request(request.clone());
                    self.requested = Some(request);
                    self.error = None;
                }
                if let Some(error) = &self.error {
                    ui.add_space(64.0);
                    ui.vertical_centered(|ui| {
                        ui.label(heading("This piece could not be opened", 18.0));
                        ui.label(muted(error.clone()));
                        ui.add_space(SPACE);
                        if ui.add(theme::primary("Next piece")).clicked() {
                            action = Some(Action::Next);
                        }
                    });
                    return;
                }
                if self.sheet.is_none() {
                    ui.add_space(64.0);
                    ui.vertical_centered(|ui| {
                        ui.spinner();
                        ui.label(muted("Engraving the score"));
                    });
                    return;
                }
                let area = ui.max_rect();
                self.score(ui);
                if let Some(next) = self.overlay(ui, area, store, audio) {
                    action = Some(next);
                }
            });
        action
    }

    fn header(
        &mut self,
        ui: &mut egui::Ui,
        store: &mut Store,
        audio: Option<&Audio>,
    ) -> Option<Action> {
        let mut action = None;
        ui.horizontal(|ui| {
            if ui.button("‹ Library").clicked() {
                action = Some(Action::Library);
            }
            ui.add_space(SPACE);
            let controls = 520.0;
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - controls).max(120.0));
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add(egui::Label::new(heading(&self.piece.title, 16.0)).truncate());
                let p = &self.piece;
                let detail = format!(
                    "{} · {} · {} · level {}",
                    p.composer,
                    p.key(),
                    p.time,
                    p.level
                );
                ui.add(egui::Label::new(muted(detail).size(12.5)).truncate());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .button("Next")
                    .on_hover_text("Enter, or the highest C")
                    .clicked()
                {
                    action = Some(Action::Next);
                }
                let running = matches!(self.run, Run::Tempo { .. });
                let label = if running {
                    "Stop"
                } else if store.state.settings.mode == Mode::Wait
                    || matches!(self.run, Run::Done { .. })
                {
                    "Restart"
                } else {
                    "Start"
                };
                let button = theme::primary(label);
                if ui
                    .add_enabled(self.ready(), button)
                    .on_hover_text("Space, or the lowest A")
                    .clicked()
                {
                    self.toggle(store, audio);
                }
                ui.add_space(SPACE);

                let mut settings = store.state.settings.clone();
                if settings.mode == Mode::Tempo {
                    ui.add_enabled_ui(!running, |ui| {
                        ui.toggle_value(&mut settings.metronome, "Metronome");
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if ui.button("+").clicked() {
                            settings.bpm += 4;
                        }
                        ui.add(
                            egui::DragValue::new(&mut settings.bpm)
                                .range(20..=220)
                                .prefix("♩ = "),
                        );
                        if ui.button("−").clicked() {
                            settings.bpm = settings.bpm.saturating_sub(4);
                        }
                        settings.bpm = settings.bpm.clamp(20, 220);
                    });
                    ui.add_space(SPACE);
                }
                let mode_changed = theme::segmented(
                    ui,
                    &mut settings.mode,
                    // Laid out right to left.
                    &[(Mode::Wait, "Wait for me"), (Mode::Tempo, "In tempo")],
                );
                if settings.bpm != store.state.settings.bpm
                    || settings.metronome != store.state.settings.metronome
                    || mode_changed
                {
                    store.state.settings = settings;
                    store.save();
                    if mode_changed {
                        self.reset(store, audio);
                    }
                }
            });
        });
        action
    }

    fn score(&mut self, ui: &mut egui::Ui) {
        let Some(sheet) = &mut self.sheet else { return };
        let flash = self
            .wrong_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(200));
        if flash {
            ui.ctx().request_repaint_after(Duration::from_millis(60));
        }
        ScrollArea::both().auto_shrink(false).show(ui, |ui| {
            let size = sheet.page.size + vec2(PAPER, PAPER) * 2.0;
            let width = ui.available_width().max(size.x + SPACE * 2.0);
            // Room below the last line lets it be scrolled to the middle.
            let (space, _) =
                ui.allocate_exact_size(vec2(width, BAND + size.y + 200.0), Sense::hover());
            let paper = Rect::from_min_size(
                pos2(space.center().x - size.x / 2.0, space.top() + BAND),
                size,
            );
            let origin = paper.min + vec2(PAPER, PAPER);
            ui.painter()
                .rect_filled(paper, theme::RADIUS, theme::SURFACE);
            if flash {
                ui.painter().rect_stroke(
                    paper,
                    theme::RADIUS,
                    egui::Stroke::new(3.0, theme::MISS),
                    egui::StrokeKind::Inside,
                );
            }
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            for (rect, texture) in &sheet.tiles {
                let at = rect.translate(origin.to_vec2());
                if ui.is_rect_visible(at) {
                    ui.painter().image(texture.id(), at, uv, Color32::WHITE);
                }
            }
            for (id, mark) in &self.marks {
                let Some(sprite) = sheet.page.notes.get(id) else {
                    continue;
                };
                let texture = sheet.notes.entry(id.clone()).or_insert_with(|| {
                    ui.ctx()
                        .load_texture("note", sprite.image.clone(), TextureOptions::LINEAR)
                });
                let tint = match mark {
                    Mark::Current => theme::ACCENT,
                    Mark::Hit => theme::HIT,
                    Mark::Miss => theme::MISS,
                };
                ui.painter().image(
                    texture.id(),
                    sprite.rect.translate(origin.to_vec2()),
                    uv,
                    tint,
                );
            }
            if let Some((top, bottom)) = self.scroll_to.take() {
                let system = Rect::from_min_max(
                    pos2(paper.left(), origin.y + top),
                    pos2(paper.left() + 1.0, origin.y + bottom),
                );
                // The first line belongs at the top, later ones in the middle.
                let align = if bottom < ui.clip_rect().height() * 0.6 {
                    Align::Min
                } else {
                    Align::Center
                };
                let target = if align == Align::Min {
                    Rect::from_min_size(space.min, vec2(1.0, 1.0))
                } else {
                    system
                };
                ui.scroll_to_rect(target, Some(align));
            }
        });
    }

    /// Count-in numbers and the result card, floating over the score.
    fn overlay(
        &mut self,
        ui: &mut egui::Ui,
        area: Rect,
        store: &Store,
        audio: Option<&Audio>,
    ) -> Option<Action> {
        let mut action = None;
        let top = pos2(area.center().x, area.top() + 14.0);
        match &self.run {
            Run::Idle => {
                hint(
                    ui,
                    top,
                    "Press Space or your lowest A to start the count-in",
                );
            }
            Run::Wait(_) if !self.started => {
                hint(
                    ui,
                    top,
                    "Play the highlighted notes. The cursor waits for you.",
                );
            }
            Run::Tempo {
                session,
                start,
                count_in,
                ..
            } => {
                let left = start
                    .saturating_duration_since(Instant::now())
                    .as_secs_f64()
                    .min(*count_in);
                if left > 0.0 {
                    let (beats, beat_type) = self.piece.meter();
                    let compound = beat_type >= 8 && beats > 3 && beats.is_multiple_of(3);
                    let beat_q = if compound {
                        1.5
                    } else {
                        4.0 / f64::from(beat_type)
                    };
                    let count = (left / (beat_q * session.seconds_per_q)).ceil();
                    let centre = pos2(area.center().x, area.top() + BAND / 2.0);
                    ui.painter().circle_filled(centre, 25.0, theme::ACCENT);
                    ui.painter().text(
                        centre,
                        Align2::CENTER_CENTER,
                        format!("{count}"),
                        FontId::new(26.0, theme::semibold()),
                        theme::SURFACE,
                    );
                }
            }
            Run::Done { headline, detail } => {
                let (headline, detail) = (headline.clone(), detail.clone());
                egui::Area::new(egui::Id::unique("result"))
                    .fixed_pos(pos2(area.center().x, area.bottom() - 16.0))
                    .pivot(Align2::CENTER_BOTTOM)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style())
                            .inner_margin(20)
                            .show(ui, |ui| {
                                ui.set_width(340.0);
                                ui.vertical_centered(|ui| {
                                    ui.label(heading(headline, 36.0));
                                    ui.label(muted(detail));
                                    ui.add_space(SPACE);
                                    if ui.add(theme::primary("Next piece")).clicked() {
                                        action = Some(Action::Next);
                                    }
                                    if ui.button("Try again").clicked() {
                                        self.start(store, audio);
                                    }
                                });
                            });
                    });
            }
            Run::Wait(_) => {}
        }
        action
    }
}

fn hint(ui: &egui::Ui, top: egui::Pos2, text: &str) {
    let painter = ui.painter();
    let galley =
        painter.layout_no_wrap(text.to_owned(), FontId::proportional(13.0), theme::SURFACE);
    let rect = Rect::from_center_size(top + vec2(0.0, 16.0), galley.size() + vec2(24.0, 12.0));
    painter.rect_filled(rect, theme::RADIUS, theme::TEXT);
    painter.galley(rect.min + vec2(12.0, 6.0), galley, theme::SURFACE);
}
