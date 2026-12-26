//! Colours, type and spacing. Nothing else in the UI should invent its own.

use std::sync::Arc;

use eframe::egui::{
    self, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, RichText,
    Stroke, TextStyle, vec2,
};

pub const BACKGROUND: Color32 = Color32::from_rgb(0xf4, 0xf4, 0xf2);
pub const SURFACE: Color32 = Color32::WHITE;
pub const HOVER: Color32 = Color32::from_rgb(0xea, 0xee, 0xf6);
pub const CONTROL: Color32 = Color32::from_rgb(0xec, 0xec, 0xe9);
pub const LINE: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xd8);
pub const TEXT: Color32 = Color32::from_rgb(0x1c, 0x1d, 0x20);
pub const MUTED: Color32 = Color32::from_rgb(0x5c, 0x5f, 0x66);
pub const ACCENT: Color32 = Color32::from_rgb(0x24, 0x56, 0xc4);
pub const HIT: Color32 = Color32::from_rgb(0x17, 0x7a, 0x42);
pub const MISS: Color32 = Color32::from_rgb(0xc0, 0x2f, 0x26);

pub const RADIUS: u8 = 8;
pub const SPACE: f32 = 8.0;

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn heading(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text)
        .family(semibold())
        .size(size)
        .color(TEXT)
}

pub fn muted(text: impl Into<String>) -> RichText {
    RichText::new(text).color(MUTED)
}

/// The one filled button of a screen.
pub fn primary(text: &str) -> Button<'_> {
    Button::new(RichText::new(text).family(semibold()).color(SURFACE))
        .fill(ACCENT)
        .min_size(vec2(96.0, 34.0))
}

/// A row of mutually exclusive choices.
pub fn segmented<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    value: &mut T,
    choices: &[(T, &str)],
) -> bool {
    let mut changed = false;
    egui::Frame::new()
        .fill(CONTROL)
        .corner_radius(RADIUS)
        .inner_margin(2)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(choice, label) in choices {
                    let selected = *value == choice;
                    let text = RichText::new(label).color(if selected { TEXT } else { MUTED });
                    let button = Button::new(text)
                        .fill(if selected {
                            SURFACE
                        } else {
                            Color32::TRANSPARENT
                        })
                        .corner_radius(RADIUS - 2)
                        .min_size(vec2(30.0, 28.0));
                    if ui.add(button).clicked() && !selected {
                        *value = choice;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let regular: &[u8] = include_bytes!("../assets/NotoSans-Regular.ttf");
    let bold: &[u8] = include_bytes!("../assets/NotoSans-SemiBold.ttf");
    // ♭, ♯ and ♩, which the text fonts lack.
    let symbols: &[u8] = include_bytes!("../assets/NotoSansSymbols-Regular.ttf");
    for (name, data) in [
        ("noto", regular),
        ("noto-semibold", bold),
        ("symbols", symbols),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(data)));
    }
    // The default fonts stay behind as a last resort.
    let fallback = fonts.families[&FontFamily::Proportional].clone();
    for (family, first) in [
        (FontFamily::Proportional, "noto"),
        (semibold(), "noto-semibold"),
    ] {
        let mut faces = vec![first.to_owned(), "symbols".to_owned()];
        faces.extend(fallback.iter().cloned());
        fonts.families.insert(family, faces);
    }
    ctx.set_fonts(fonts);

    ctx.set_theme(egui::Theme::Light);
    ctx.all_styles_mut(|style| {
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(12.0)),
            (TextStyle::Body, FontId::proportional(14.0)),
            (TextStyle::Button, FontId::proportional(14.0)),
            (TextStyle::Heading, FontId::new(20.0, semibold())),
            (TextStyle::Monospace, FontId::monospace(13.0)),
        ]
        .into();
        style.spacing.item_spacing = vec2(SPACE, SPACE);
        style.spacing.button_padding = vec2(12.0, 6.0);
        style.spacing.interact_size.y = 32.0;
        style.interaction.selectable_labels = false;

        let v = &mut style.visuals;
        v.panel_fill = BACKGROUND;
        v.window_fill = SURFACE;
        v.extreme_bg_color = SURFACE;
        v.override_text_color = Some(TEXT);
        v.weak_text_color = Some(MUTED);
        v.selection.bg_fill = HOVER;
        v.selection.stroke = Stroke::new(1.0, ACCENT);
        for (widget, fill) in [
            (&mut v.widgets.noninteractive, SURFACE),
            (&mut v.widgets.inactive, CONTROL),
            (&mut v.widgets.hovered, HOVER),
            (&mut v.widgets.active, HOVER),
            (&mut v.widgets.open, HOVER),
        ] {
            widget.corner_radius = CornerRadius::same(RADIUS);
            widget.weak_bg_fill = fill;
            widget.bg_fill = fill;
            widget.bg_stroke = Stroke::NONE;
            widget.fg_stroke = Stroke::new(1.5, TEXT);
            widget.expansion = 0.0;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
        // Keyboard focus must stay visible.
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    });
}
