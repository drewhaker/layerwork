//! Shared type, color and controls for the desktop workspaces.
use eframe::egui::{self, vec2, Color32, FontFamily, FontId, RichText, Stroke, Ui};
use std::{collections::HashMap, sync::LazyLock};
mod marks;

pub const INK: Color32 = Color32::from_rgb(13, 15, 18);
pub const TEAL: Color32 = Color32::from_rgb(0, 91, 81);
pub const MUTED: Color32 = Color32::from_rgb(66, 74, 88);
pub const MINT: Color32 = Color32::from_rgb(214, 249, 237);
pub const LINE: Color32 = Color32::from_rgb(211, 217, 225);
pub const AMBER: Color32 = Color32::from_rgb(255, 171, 0);
pub const TOP: Color32 = Color32::from_rgb(0, 56, 53);
pub const GREEN: Color32 = Color32::from_rgb(0, 144, 88);
pub const PAPER: Color32 = Color32::WHITE;

const BOOK: &str = "Roboto";
const BOLD: &str = "Roboto Bold";
const ICONS: &str = "Lucide";

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}
pub fn strong(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(bold(size))
}

pub fn install(ctx: &egui::Context) {
    use egui::{FontData, TextStyle::*};
    let mut f = egui::FontDefinitions::default();
    for (name, bytes) in [
        (
            BOOK,
            include_bytes!("../assets/fonts/Roboto-Book.ttf").as_slice(),
        ),
        (
            BOLD,
            include_bytes!("../assets/fonts/Roboto-Bold.ttf").as_slice(),
        ),
        (
            ICONS,
            include_bytes!("../assets/fonts/Lucide.ttf").as_slice(),
        ),
    ] {
        f.font_data
            .insert(name.to_owned(), FontData::from_static(bytes).into());
    }
    let fallback = f.families[&FontFamily::Proportional].clone();
    for (family, face) in [
        (FontFamily::Proportional, BOOK),
        (FontFamily::Name(BOLD.into()), BOLD),
        (FontFamily::Name(ICONS.into()), ICONS),
    ] {
        let mut names = vec![face.to_owned()];
        if face != ICONS {
            names.push(ICONS.to_owned());
        }
        names.extend(fallback.iter().cloned());
        f.families.insert(family, names);
    }
    ctx.set_fonts(f);
    ctx.set_visuals(egui::Visuals::light());
    ctx.style_mut(|s| {
        s.text_styles.extend([
            (Body, regular(18.)),
            (Heading, bold(26.)),
            (Button, regular(18.)),
            (Small, regular(15.)),
            (Monospace, FontId::monospace(16.)),
        ]);
        s.spacing.item_spacing = vec2(10., 10.);
        s.spacing.interact_size = vec2(44., 44.);
        s.spacing.button_padding = vec2(12., 7.);
        s.spacing.icon_width = 22.;
        s.spacing.icon_width_inner = 14.;
        s.spacing.icon_spacing = 8.;
        s.spacing.combo_height = 340.;
        s.spacing.menu_margin = egui::Margin::same(7);
        s.spacing.scroll.floating_width = 7.;
        let v = &mut s.visuals;
        v.panel_fill = PAPER;
        v.extreme_bg_color = PAPER;
        v.faint_bg_color = Color32::from_rgb(246, 248, 251);
        v.window_fill = PAPER;
        v.window_stroke = Stroke::new(1., LINE);
        v.window_corner_radius = egui::CornerRadius::same(15);
        v.menu_corner_radius = egui::CornerRadius::same(10);
        v.selection.bg_fill = MINT;
        v.selection.stroke = Stroke::new(1., TEAL);
        v.hyperlink_color = TEAL;
        v.text_cursor.stroke.color = TEAL;
        v.warn_fg_color = Color32::from_rgb(156, 79, 0);
        v.error_fg_color = Color32::from_rgb(171, 37, 28);
        for w in [
            &mut v.widgets.noninteractive,
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
            &mut v.widgets.open,
        ] {
            w.fg_stroke = Stroke::new(1.5, INK);
            w.bg_stroke = Stroke::new(1.25, Color32::from_rgb(197, 203, 213));
            w.weak_bg_fill = PAPER;
            w.bg_fill = PAPER;
            w.corner_radius = egui::CornerRadius::same(9);
            w.expansion = 0.;
        }
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.1, LINE);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(236, 251, 246);
        v.widgets.hovered.bg_stroke = Stroke::new(1.25, TEAL);
        for w in [&mut v.widgets.open, &mut v.widgets.active] {
            w.weak_bg_fill = MINT;
            w.bg_fill = MINT;
            w.bg_stroke = Stroke::new(1.5, TEAL);
        }
    });
}

pub fn glyph(name: &str) -> &'static str {
    static INDEX: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../assets/fonts/icons.json"))
            .expect("bundled Lucide index")
    });
    INDEX.get(name).copied().unwrap_or("•")
}
fn symbol(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICONS.into()))
}
pub fn icon(name: &str, size: f32) -> RichText {
    RichText::new(glyph(name)).font(symbol(size))
}
pub fn paint_icon(ui: &Ui, center: egui::Pos2, name: &str, size: f32, color: Color32) {
    if marks::draw(ui, center, name, size, color) {
        return;
    }
    ui.painter().text(
        center,
        egui::Align2::CENTER_CENTER,
        glyph(name),
        symbol(size),
        color,
    );
}

pub fn action(
    ui: &mut Ui,
    label: &str,
    leading_icon: &str,
    width: f32,
    height: f32,
    primary: bool,
) -> egui::Response {
    let fg = if primary { PAPER } else { INK };
    let size = (height * 0.43).clamp(16., 22.);
    let mut text = egui::text::LayoutJob::default();
    if !leading_icon.is_empty() {
        text.append(
            glyph(leading_icon),
            0.,
            egui::TextFormat::simple(symbol(size * 1.18), fg),
        );
    }
    if !label.is_empty() {
        text.append(
            label,
            if leading_icon.is_empty() { 0. } else { 9. },
            egui::TextFormat::simple(bold(size), fg),
        );
    }
    ui.scope(|ui| {
        if primary {
            let w = &mut ui.visuals_mut().widgets;
            for (skin, fill) in [
                (&mut w.inactive, TEAL),
                (&mut w.hovered, Color32::from_rgb(0, 114, 96)),
                (&mut w.active, TOP),
            ] {
                skin.weak_bg_fill = fill;
                skin.bg_stroke = Stroke::new(1., fill);
            }
        }
        let w = width.min(ui.available_width()).max(0.);
        let b = egui::Button::new(text)
            .min_size(vec2(w, height))
            .corner_radius(9.);
        let response = if w > 0. {
            ui.add_sized([w, height], b.truncate())
        } else {
            ui.add(b)
        };
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
        });
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bundled_faces_render_the_workspace_controls() {
        let ctx = egui::Context::default();
        install(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            ctx.fonts(|fonts| {
                for name in [
                    "box",
                    "printer",
                    "git-branch",
                    "settings",
                    "circle-plus",
                    "arrow-up-right",
                    "spool",
                ] {
                    assert_ne!(glyph(name), "•");
                    assert!(
                        fonts.has_glyph(&symbol(24.), glyph(name).chars().next().unwrap()),
                        "{name}"
                    );
                }
                for font in [regular(18.), bold(24.)] {
                    assert!(fonts.has_glyph(&font, 'Ø'));
                }
            });
        });
    }
}
