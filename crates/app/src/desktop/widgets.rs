//! Compact, keyboard-operable controls shared by the fixed parts of the window.
use crate::skin::{bold, paint_icon, regular, ACTION, INK, LINE, MUTED, PAPER, SELECTED};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, UiBuilder,
};
use layerwork_domain::Printer;
use std::hash::Hash;

pub(super) fn zone(parent: &mut Ui, id: impl Hash, rect: Rect) -> Ui {
    let mut child = parent.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(parent.clip_rect().intersect(rect));
    child
}

pub(super) fn rect(parent: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(parent.min + vec2(x, y), vec2(w, h))
}

pub(super) fn rule(ui: &Ui, start: egui::Pos2, end: egui::Pos2) {
    ui.painter()
        .line_segment([start, end], Stroke::new(1.25, LINE));
}

pub(super) fn hit(ui: &Ui, id: impl Hash, bounds: Rect, label: &str) -> Response {
    let response = ui.interact(bounds, ui.make_persistent_id(id), Sense::click());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), label)
    });
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A single primary approval action. Leave room for the full action name
/// before the play glyph, even in the narrow inspector.
pub(super) fn preview_action(ui: &Ui, row: Rect, label: &str, short: &str) -> Response {
    let response = hit(ui, ("preview", label), row, label);
    let fill = if response.hovered() || response.has_focus() {
        crate::skin::ACTION_HOVER
    } else {
        ACTION
    };
    ui.painter().rect_filled(row, 10, fill);
    let font = bold(if row.width() < 190. { 18. } else { 20. });
    let width = ui.fonts(|f| f.layout_no_wrap(label.into(), font.clone(), PAPER).size().x);
    let icon = row.width() >= width + 47.;
    let caption = if row.width() < width + 12. {
        short
    } else {
        label
    };
    let area = row.shrink2(vec2(3., 0.));
    let area = if icon {
        area.with_max_x(area.right() - 32.)
    } else {
        area
    };
    text(ui, area, Align::Center, caption, font, PAPER);
    if icon {
        paint_icon(
            ui,
            row.center() + vec2(width * 0.5 + 11., 0.),
            "play",
            21.,
            PAPER,
        );
    }
    response
}

/// Keep long project, material and part names on one line. The underlying
/// accessible control retains its full name.
pub(super) fn text(ui: &Ui, bounds: Rect, align: Align, label: &str, font: FontId, color: Color32) {
    if !bounds.is_positive() || !ui.is_rect_visible(bounds) {
        return;
    }
    let mut job =
        egui::text::LayoutJob::simple_singleline(label.replace(['\r', '\n'], " "), font, color);
    job.wrap.max_width = bounds.width();
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = ui.fonts(|fonts| fonts.layout_job(job));
    let pos = Align2([align, Align::Center])
        .align_size_within_rect(galley.size(), bounds)
        .min;
    ui.painter()
        .with_clip_rect(ui.clip_rect().intersect(bounds))
        .galley(pos, galley, color);
}

pub(super) fn surface(ui: &Ui, r: &Response, selected: bool) {
    let focus = r.has_focus() || r.hovered();
    let border = if focus { ACTION } else { crate::skin::BORDER };
    let fill = if selected {
        SELECTED
    } else if focus {
        crate::skin::HOVER
    } else {
        PAPER
    };
    let rect = r.rect;
    if !selected {
        ui.painter().rect_filled(
            rect.translate(vec2(0., 2.)),
            9,
            Color32::from_black_alpha(10),
        );
    }
    let stroke = if selected && !focus {
        Stroke::NONE
    } else {
        Stroke::new(1.25, border)
    };
    ui.painter().rect(rect, 9, fill, stroke, StrokeKind::Inside);
}

pub(super) fn popup(ui: &Ui, response: &Response, width: f32, contents: impl FnOnce(&mut Ui)) {
    choice_popup(ui, response, width, Menu::Simple, contents);
}

// A disclosure must stay inside the same bounded, keyboard-accessible popup.
// The caller closes it when the user actually chooses an action.
pub(super) fn expandable_popup(
    ui: &Ui,
    response: &Response,
    width: f32,
    contents: impl FnOnce(&mut Ui),
) {
    choice_popup(ui, response, width, Menu::Expandable, contents);
}

enum Menu {
    Simple,
    Expandable,
    Printer,
}

const PRINTER_ROW: f32 = 56.;
const MENU_GAP: f32 = 3.;

// Keep the other brands reachable above a long, expanded printer list.
pub(super) fn printer_brands(current: Printer) -> impl Iterator<Item = layerwork_domain::Brand> {
    let mut brands = layerwork_domain::Brand::ALL;
    brands.sort_by_key(|&brand| brand == current.brand());
    brands.into_iter()
}

pub(super) fn printer_popup(
    ui: &Ui,
    response: &Response,
    width: f32,
    current: Printer,
    label: impl Fn(Printer) -> String,
) -> Option<Printer> {
    let mut choice = None;
    choice_popup(ui, response, width, Menu::Printer, |ui| {
        for brand in printer_brands(current) {
            egui::CollapsingHeader::new(egui::RichText::new(brand.label()).font(bold(18.)))
                .id_salt((response.id, current.brand(), brand))
                .default_open(brand == current.brand())
                .show(ui, |ui| {
                    for p in Printer::ALL.into_iter().filter(|p| p.brand() == brand) {
                        if printer_item(
                            ui,
                            p,
                            &format!("{} {}", brand.label(), label(p)),
                            p == current,
                        ) {
                            if p != current {
                                choice = Some(p);
                            }
                            ui.memory_mut(|m| m.close_popup());
                        }
                    }
                });
        }
    });
    choice
}

fn choice_popup(
    ui: &Ui,
    response: &Response,
    width: f32,
    menu: Menu,
    contents: impl FnOnce(&mut Ui),
) {
    let id = response.id.with("choices");
    if response.clicked() {
        ui.memory_mut(|m| m.toggle_popup(id));
    }
    if !ui.memory(|m| m.is_popup_open(id)) {
        return;
    }
    let screen = ui.ctx().screen_rect();
    let top = response.rect.top() - screen.top();
    let bottom = screen.bottom() - response.rect.bottom();
    let above = bottom < 292. && bottom < top;
    let limit = (if above { top } else { bottom } - 24.).clamp(64., 550.);
    egui::popup::popup_above_or_below_widget(
        ui,
        id,
        response,
        if above {
            egui::AboveOrBelow::Above
        } else {
            egui::AboveOrBelow::Below
        },
        if !matches!(menu, Menu::Simple) {
            egui::popup::PopupCloseBehavior::CloseOnClickOutside
        } else {
            egui::popup::PopupCloseBehavior::CloseOnClick
        },
        |ui| {
            ui.set_width(width.min(screen.width() - 24.));
            ui.spacing_mut().item_spacing.y = MENU_GAP;
            let mut scroll = egui::ScrollArea::vertical().max_height(limit);
            if matches!(menu, Menu::Expandable) {
                // Allow an open popup to grow beyond its previous frame, then
                // shrink to fit the rows when the disclosure closes again.
                scroll = scroll.min_scrolled_height(limit);
                if response.clicked() {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
            }
            if matches!(menu, Menu::Printer) {
                // Leave room for model dimensions while a brand is expanded.
                let stride = PRINTER_ROW + MENU_GAP;
                let rows =
                    (((limit.min(ui.available_height()) + MENU_GAP) / stride) as usize).clamp(1, 6);
                scroll = scroll
                    .max_height(stride * rows as f32 - MENU_GAP)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
                if response.clicked() {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
            }
            scroll.show(ui, |ui| {
                ui.with_layout(Layout::top_down_justified(Align::Min), contents);
            });
        },
    );
}

pub(super) fn item(ui: &mut Ui, icon: &str, label: &str, selected: bool) -> bool {
    item_response(ui, icon, label, selected).clicked()
}

pub(super) fn item_response(ui: &mut Ui, icon: &str, label: &str, selected: bool) -> Response {
    let (bounds, r) = ui.allocate_exact_size(vec2(ui.available_width(), 42.), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    if r.hovered() || r.has_focus() || selected {
        ui.painter().rect_filled(bounds, 7, SELECTED);
    }
    if !icon.is_empty() {
        paint_icon(
            ui,
            bounds.left_center() + vec2(21., 0.),
            icon,
            22.,
            if selected { ACTION } else { MUTED },
        );
    }
    let left = if icon.is_empty() { 10. } else { 41. };
    text(
        ui,
        rect(bounds, left, 0., bounds.width() - left - 10., 42.),
        Align::Min,
        label,
        if selected { bold(18.) } else { regular(18.) },
        INK,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The accessible name stays the machine label. Keep XYZ visible even on a
/// narrow menu, where a suffix on the same line would be clipped.
fn printer_item(ui: &mut Ui, printer: Printer, label: &str, selected: bool) -> bool {
    let (bounds, r) =
        ui.allocate_exact_size(vec2(ui.available_width(), PRINTER_ROW), Sense::click());
    r.widget_info(|| {
        egui::WidgetInfo::selected(
            egui::WidgetType::SelectableLabel,
            ui.is_enabled(),
            selected,
            label,
        )
    });
    if r.hovered() || r.has_focus() || selected {
        ui.painter().rect_filled(bounds, 7, SELECTED);
    }
    let [x, y, z] = printer.volume_mm();
    let left = if bounds.width() >= 260. { 43. } else { 11. };
    let w = bounds.width() - left - 7.;
    if left > 11. {
        paint_icon(
            ui,
            bounds.left_center() + vec2(22., 0.),
            if selected { "check" } else { "printer" },
            23.,
            if selected { ACTION } else { MUTED },
        );
    }
    text(
        ui,
        rect(bounds, left, 2., w, 28.),
        Align::Min,
        label,
        if selected { bold(18.) } else { regular(18.) },
        INK,
    );
    text(
        ui,
        rect(bounds, left, 28., w, 24.),
        Align::Min,
        &format!("{x} × {y} × {z} mm"),
        regular(16.),
        MUTED,
    );
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

pub(super) fn tick(ui: &Ui, bounds: Rect, size: f32, color: Color32) {
    let p = pos2(bounds.right() - size * 0.5, bounds.center().y);
    ui.painter().circle_filled(p, size * 0.5, color);
    paint_icon(ui, p, "check", size * 0.76, PAPER);
}
