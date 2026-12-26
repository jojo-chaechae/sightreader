//! The list of pieces.

use eframe::egui::{
    self, Align, Color32, ComboBox, FontId, Key, Layout, Rect, ScrollArea, Sense, TextEdit, pos2,
    vec2,
};

use crate::library::{Filters, Piece, Sort, filter};
use crate::store::Store;
use crate::theme::{self, SPACE, heading, muted};

const ROW: f32 = 56.0;
const COLUMN: f32 = 880.0;

pub struct LibraryView {
    seed: u64,
    more: bool,
}

impl Default for LibraryView {
    fn default() -> Self {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos() as u64);
        Self { seed, more: false }
    }
}

impl LibraryView {
    /// Returns the piece the player picked.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        pieces: &[Piece],
        store: &mut Store,
    ) -> Option<usize> {
        let mut picked = None;
        let side = ((ui.available_width() - COLUMN) / 2.0).max(SPACE * 2.0);
        egui::Frame::new()
            .inner_margin(egui::Margin::symmetric(side.min(127.0) as i8, 16))
            .show(ui, |ui| {
                let mut filters = store.state.filters.clone();
                let matches = self.controls(ui, &mut filters, pieces, store);
                if filters != store.state.filters {
                    store.state.filters = filters;
                    store.save();
                }
                if let Some(index) = matches.surprise {
                    picked = Some(index);
                }
                ui.add_space(SPACE);
                if matches.list.is_empty() {
                    ui.add_space(48.0);
                    ui.vertical_centered(|ui| {
                        ui.label(heading("No pieces match these filters", 18.0));
                        ui.label(muted(
                            "Widen the level or key, or include pieces you have played.",
                        ));
                        ui.add_space(SPACE);
                        if ui.add(theme::primary("Reset filters")).clicked() {
                            store.state.filters = Filters::default();
                            store.save();
                        }
                    });
                    return;
                }
                ScrollArea::vertical().auto_shrink(false).show_rows(
                    ui,
                    ROW - ui.spacing().item_spacing.y,
                    matches.list.len(),
                    |ui, rows| {
                        for &index in &matches.list[rows] {
                            let levels = store.state.filters.level == 0;
                            if row(ui, &pieces[index], store, levels).clicked() {
                                picked = Some(index);
                            }
                        }
                    },
                );
            });
        picked
    }

    fn controls(
        &mut self,
        ui: &mut egui::Ui,
        filters: &mut Filters,
        pieces: &[Piece],
        store: &Store,
    ) -> Matches {
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut filters.search)
                    .hint_text(muted("Search title or composer"))
                    .desired_width(ui.available_width() - 150.0)
                    .margin(vec2(12.0, 8.0)),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if self.more {
                    "Fewer filters"
                } else {
                    "More filters"
                };
                if ui.button(label).clicked() {
                    self.more = !self.more;
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(muted("Level"));
            theme::segmented(
                ui,
                &mut filters.level,
                &[(0, "Any"), (1, "1"), (2, "2"), (3, "3"), (4, "4"), (5, "5")],
            );
            ui.add_space(SPACE);
            ui.label(muted("Hands"));
            theme::segmented(
                ui,
                &mut filters.hands,
                &[(0, "Any"), (1, "Alternating"), (2, "Together")],
            );
        });
        if self.more {
            ui.horizontal(|ui| {
                ui.label(muted("Key"));
                let sharps = |n: u8| match n {
                    7 => "Any".to_owned(),
                    0 => "No ♯ or ♭".to_owned(),
                    n => format!("Up to {n} ♯ or ♭"),
                };
                ComboBox::from_id_salt("key")
                    .selected_text(sharps(filters.max_fifths))
                    .show_ui(ui, |ui| {
                        for n in [7, 0, 1, 2, 3, 4] {
                            ui.selectable_value(&mut filters.max_fifths, n, sharps(n));
                        }
                    });
                ui.label(muted("Time"));
                let meter = |t: &str| {
                    if t.is_empty() {
                        "Any".to_owned()
                    } else {
                        t.to_owned()
                    }
                };
                ComboBox::from_id_salt("time")
                    .selected_text(meter(&filters.time))
                    .show_ui(ui, |ui| {
                        for t in ["", "4/4", "3/4", "2/4", "2/2", "6/8", "3/8", "9/8", "12/8"] {
                            ui.selectable_value(&mut filters.time, t.to_owned(), meter(t));
                        }
                    });
                ui.label(muted("Length"));
                let length = |n: u32| match n {
                    80 => "Any".to_owned(),
                    n => format!("Up to {n} bars"),
                };
                ComboBox::from_id_salt("bars")
                    .selected_text(length(filters.max_bars))
                    .show_ui(ui, |ui| {
                        for n in [80, 16, 32, 48] {
                            ui.selectable_value(&mut filters.max_bars, n, length(n));
                        }
                    });
                ui.label(muted("Order"));
                ComboBox::from_id_salt("sort")
                    .selected_text(filters.sort.label())
                    .show_ui(ui, |ui| {
                        for sort in Sort::ALL {
                            ui.selectable_value(&mut filters.sort, sort, sort.label());
                        }
                    });
                ui.checkbox(&mut filters.unplayed, "Unplayed only");
            });
        }

        let list = filter(pieces, filters, &store.state.history, self.seed);
        let mut surprise = None;
        ui.add_space(SPACE);
        ui.horizontal(|ui| {
            ui.label(muted(format!("{} pieces", list.len())));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let enter = !ui.ctx().egui_wants_keyboard_input()
                    && ui.input(|i| i.key_pressed(Key::Enter));
                let clicked = ui
                    .add_enabled(!list.is_empty(), theme::primary("Surprise me"))
                    .clicked();
                if (clicked || enter) && !list.is_empty() {
                    self.seed = self
                        .seed
                        .wrapping_mul(6_364_136_223_846_793_005)
                        .wrapping_add(1);
                    surprise = Some(list[(self.seed >> 33) as usize % list.len()]);
                }
            });
        });
        Matches { list, surprise }
    }
}

struct Matches {
    list: Vec<usize>,
    surprise: Option<usize>,
}

fn row(ui: &mut egui::Ui, piece: &Piece, store: &Store, show_level: bool) -> egui::Response {
    let height = ROW - ui.spacing().item_spacing.y;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &piece.title));
    let fill = if response.hovered() || response.has_focus() {
        theme::HOVER
    } else {
        theme::SURFACE
    };
    ui.painter().rect_filled(rect, theme::RADIUS, fill);

    let record = store.state.history.get(&piece.id);
    let (score, colour) = match record {
        Some(r) => match r.best {
            Some(best) => (format!("{}%", (best * 100.0) as u32), theme::HIT),
            None => ("started".to_owned(), theme::MUTED),
        },
        None => (String::new(), Color32::TRANSPARENT),
    };

    // Text is clipped rather than wrapped, so rows stay one height.
    let text = Rect::from_min_max(rect.min, pos2(rect.right() - 150.0, rect.bottom()));
    let painter = ui.painter().with_clip_rect(text);
    let left = rect.left() + 16.0;
    painter.text(
        pos2(left, rect.top() + 16.0),
        egui::Align2::LEFT_CENTER,
        &piece.title,
        FontId::new(14.5, theme::semibold()),
        theme::TEXT,
    );
    let plural = if piece.bars == 1 { "" } else { "s" };
    painter.text(
        pos2(left, rect.top() + 34.0),
        egui::Align2::LEFT_CENTER,
        format!(
            "{}   ·   {}   ·   {}   ·   {} bar{plural}",
            piece.composer,
            piece.key(),
            piece.time,
            piece.bars
        ),
        FontId::proportional(12.5),
        theme::MUTED,
    );
    let painter = ui.painter();
    if show_level {
        painter.text(
            pos2(rect.right() - 16.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            format!("Level {}", piece.level),
            FontId::proportional(12.5),
            theme::MUTED,
        );
    }
    painter.text(
        pos2(
            rect.right() - if show_level { 90.0 } else { 16.0 },
            rect.center().y,
        ),
        egui::Align2::RIGHT_CENTER,
        score,
        FontId::proportional(13.0),
        colour,
    );
    response
}
