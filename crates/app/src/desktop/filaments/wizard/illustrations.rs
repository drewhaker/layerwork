//! Draw both choices from the same spool renderer as the shelf. The editor
//! label follows the current inputs, including the actual print temperatures.
use super::*;
use crate::desktop::widgets::{hit, text};
use egui::StrokeKind;

pub(super) fn choices(ui: &mut Ui, method: &mut Method, height: f32) {
    let width = ui.available_width();
    let side_by_side = width >= 665.;
    let gap = 18.;
    let size = if side_by_side {
        vec2((width - gap) * 0.5, (height - 118.).clamp(240., 402.))
    } else {
        vec2(width, ((height - 115. - gap) * 0.5).clamp(165., 242.))
    };
    if side_by_side {
        ui.add_space((height - 486.).clamp(0., 18.));
    }
    ui.vertical_centered(|ui| {
        ui.label(skin::strong(
            "How would you like to start?",
            if side_by_side { 35. } else { 24. },
        ));
    });
    ui.add_space(if side_by_side { 14. } else { 4. });
    let (area, _) = ui.allocate_exact_size(
        vec2(
            width,
            if side_by_side {
                size.y
            } else {
                size.y * 2. + gap
            },
        ),
        Sense::hover(),
    );
    for (option, heading, description) in [
        (
            Method::Scan,
            "Scan a label",
            "Use photos to fill in the details.",
        ),
        (
            Method::Manual,
            "Enter manually",
            "Type in the details from your spool.",
        ),
    ] {
        let corner = if option == Method::Scan {
            area.min
        } else {
            area.max - size
        };
        let bounds = Rect::from_min_size(corner, size);
        let response = hit(ui, heading, bounds, heading);
        if response.clicked() {
            *method = option;
        }
        let chosen = *method == option;
        let focus = response.hovered() || response.has_focus();
        let accent = if chosen || focus {
            skin::ACTION
        } else {
            skin::BORDER
        };
        let fill = if chosen {
            skin::SELECTED
        } else if focus {
            skin::HOVER
        } else {
            skin::PAPER
        };
        let painter = ui.painter().clone();
        painter.rect(
            bounds,
            15,
            fill,
            Stroke::new(if chosen { 2.5 } else { 1.5 }, accent),
            StrokeKind::Inside,
        );
        let dot = bounds.min + vec2(32., 32.);
        painter.circle(dot, 15., skin::PAPER, Stroke::new(2., accent));
        if chosen {
            painter.circle_filled(dot, 10., skin::ACTION);
        }
        let title_size = if side_by_side {
            (size.x * 0.064).clamp(25., 35.)
        } else {
            22.
        };
        let caption = if side_by_side { 88. } else { 63. };
        let image_area = bounds
            .shrink2(vec2(37., 12.))
            .with_max_y(bounds.bottom() - caption);
        let h = image_area.height().min(image_area.width() / 1.78);
        let image = Rect::from_center_size(image_area.center(), vec2(1.78 * h, h));
        if option == Method::Scan {
            phone(ui, image);
        } else {
            form(ui, image);
        }
        painter.text(
            bounds.center_bottom() - vec2(0., caption),
            Align2::CENTER_TOP,
            heading,
            skin::bold(title_size),
            skin::INK,
        );
        painter.text(
            bounds.center_bottom() - vec2(0., if side_by_side { 19. } else { 12. }),
            Align2::CENTER_BOTTOM,
            description,
            skin::regular((size.x * 0.054).clamp(13., 22.)),
            skin::INK,
        );
    }
    ui.add_space(7.);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new("You can edit every field before saving.")
                .size(if side_by_side { 20. } else { 16. })
                .italics(),
        );
    });
}

const THREAD: Color32 = Color32::from_rgb(0, 157, 145);

fn phone(ui: &mut Ui, bounds: Rect) {
    let p = ui.painter().clone();
    let h = bounds.height();
    let body = bounds.shrink(h * 0.09);
    let edge = Color32::from_gray(52);
    p.rect(
        body,
        h * 0.095,
        Color32::from_gray(26),
        Stroke::new(h * 0.015, edge),
        StrokeKind::Inside,
    );
    let screen = body.shrink2(vec2(h * 0.19, h * 0.04));
    let mut screen_ui = ui.new_child(egui::UiBuilder::new().max_rect(screen));
    screen_ui.set_clip_rect(ui.clip_rect().intersect(screen));
    let reel = Rect::from_center_size(
        screen.center() - vec2(h * 0.3, 0.),
        vec2(h * 1.46, h * 1.65),
    );
    spool::paint(&screen_ui, reel, THREAD);
    let focus = Rect::from_center_size(screen.center(), vec2(h * 0.75, h * 0.48));
    let label = focus.shrink(h * 0.055);
    p.rect_filled(label, h * 0.03, skin::PAPER);
    p.text(
        label.center_top() + vec2(0., h * 0.02),
        Align2::CENTER_TOP,
        "PLA",
        skin::bold(h * 0.105),
        Color32::BLACK,
    );
    p.text(
        label.center(),
        Align2::CENTER_CENTER,
        "1.75 mm",
        skin::regular(h * 0.075),
        Color32::BLACK,
    );
    p.circle_filled(label.left_center() + vec2(h * 0.088, 0.), h * 0.033, THREAD);
    for i in 0..19 {
        let x = label.center().x + (i as f32 - 9.) * h * 0.027;
        p.vline(
            x,
            (label.bottom() - h * 0.12)..=(label.bottom() - h * 0.034),
            Stroke::new(
                if i % 3 == 0 { 0.018 * h } else { 0.009 * h },
                Color32::BLACK,
            ),
        );
    }
    for anchor in [
        focus.left_top(),
        focus.right_top(),
        focus.left_bottom(),
        focus.right_bottom(),
    ] {
        let d = (focus.center() - anchor) * 0.26;
        for v in [vec2(d.x, 0.), vec2(0., d.y)] {
            p.line_segment([anchor, anchor + v], Stroke::new(h * 0.018, skin::AMBER));
        }
    }
    let shutter = body.right_center() - vec2(h * 0.096, 0.);
    p.circle_stroke(shutter, h * 0.063, Stroke::new(1.5, Color32::WHITE));
    p.circle_filled(shutter, h * 0.048, Color32::WHITE);
    skin::paint_icon(
        ui,
        shutter + vec2(0., h * 0.205),
        "image",
        h * 0.09,
        Color32::WHITE,
    );
    skin::paint_icon(
        ui,
        body.left_top() + vec2(h * 0.1, h * 0.145),
        "zap",
        h * 0.09,
        Color32::WHITE,
    );
}

fn form(ui: &Ui, bounds: Rect) {
    let p = ui.painter();
    let h = bounds.height();
    let reel = Rect::from_center_size(
        bounds.center() - vec2(h * 0.42, 0.),
        vec2(h * 0.665, h * 0.93),
    );
    spool::paint(ui, reel, THREAD);
    let sheet = Rect::from_center_size(
        bounds.center() + vec2(h * 0.34, 0.),
        vec2(h * 0.64, h * 0.61),
    );
    p.rect(
        sheet,
        h * 0.042,
        skin::PAPER,
        Stroke::new(1.7, skin::BORDER),
        StrokeKind::Inside,
    );
    p.hline(
        (sheet.left() + 0.08 * h)..=(sheet.right() - 0.08 * h),
        sheet.top() + h * 0.115,
        Stroke::new(h * 0.035, skin::BORDER),
    );
    for (y, width) in [(0.31, 0.49), (0.465, 0.36)] {
        let input = Rect::from_min_size(
            sheet.min + vec2(h * 0.075, h * (y - 0.042)),
            vec2(h * width, 0.084 * h),
        );
        p.rect_stroke(
            input,
            h * 0.018,
            Stroke::new(1.6, skin::MUTED),
            StrokeKind::Inside,
        );
    }
    skin::paint_icon(
        ui,
        sheet.right_bottom() - vec2(0.01 * h, 0.11 * h),
        "pencil",
        0.39 * h,
        Color32::from_rgb(225, 122, 11),
    );
}

fn temperature_label(name: &str, fixed: u16, range: Option<layerwork_domain::Range>) -> String {
    match range {
        Some(range) => format!("{name} {}–{} °C", range.min, range.max),
        None => format!("{name} {fixed} °C"),
    }
}

/// A live paper label on the front flange. Never paint a sample brand or
/// measurements the user has not chosen.
pub(super) fn spool_label(ui: &Ui, bounds: Rect, filament: &Filament, settings: &Properties) {
    let color = Color32::from_hex(&filament.color).unwrap_or(Color32::GRAY);
    spool::paint(ui, bounds, color);
    let h = bounds.height();
    let label = Rect::from_center_size(
        bounds.center() + vec2(h * 0.1575, 0.),
        vec2(h * 0.48, h * 0.48),
    );
    ui.painter().rect_filled(label, 7., skin::PAPER);
    let c = &settings.claims;
    let name = if c.manufacturer.trim().is_empty() && !filament.name.trim().is_empty() {
        filament.name.clone()
    } else {
        format!("{} {}", c.manufacturer.trim(), filament.family)
    };
    let shade = if c.color.trim().is_empty() {
        &filament.color
    } else {
        &c.color
    };
    let items = [
        name.trim(),
        shade,
        &format!("{} mm", settings.diameter_mm),
        &temperature_label("Nozzle", filament.nozzle_c, c.nozzle),
        &temperature_label("Bed", filament.bed_c, c.bed),
    ];
    for (i, value) in items.into_iter().enumerate() {
        let row = Rect::from_min_size(
            label.min + vec2(h * 0.023, h * (0.018 + 0.089 * i as f32)),
            vec2(label.width() - h * 0.046, h * 0.087),
        );
        let font = if i < 2 {
            skin::bold(h * 0.055)
        } else {
            skin::regular(h * 0.048)
        };
        let width = ui.fonts(|fonts| {
            fonts
                .layout_no_wrap(value.to_owned(), font.clone(), Color32::BLACK)
                .size()
                .x
        });
        let mut font = font;
        if width > row.width() {
            font.size *= row.width() / width;
        }
        text(ui, row, Align::Min, value, font, Color32::BLACK);
    }
}

#[cfg(test)]
mod tests {
    use super::temperature_label;
    use layerwork_domain::Range;

    #[test]
    fn temperature_label_tracks_current_range_or_fixed_value() {
        assert_eq!(
            temperature_label(
                "Nozzle",
                210,
                Some(Range {
                    min: 220.,
                    max: 240.
                })
            ),
            "Nozzle 220–240 °C"
        );
        assert_eq!(
            temperature_label("Bed", 55, Some(Range { min: 60., max: 70. })),
            "Bed 60–70 °C"
        );
        assert_eq!(temperature_label("Nozzle", 215, None), "Nozzle 215 °C");
        assert_eq!(temperature_label("Bed", 60, None), "Bed 60 °C");
    }
}
