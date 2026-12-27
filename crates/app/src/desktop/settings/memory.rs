//! Machine-local geometry allowance. Store a fraction, never a machine's RAM
//! size, so copying preferences cannot select more than the new machine has.
use super::*;
use crate::skin::{AMBER, INSET, PAPER};
use layerwork_domain::SolidBudget;
use std::sync::OnceLock;

const MIB: u64 = 1 << 20;
const GIB: u64 = 1024 * MIB;
const MIN_BYTES: u64 = 64 * MIB;
const FULL: u16 = 10_000;
const CAUTION: u16 = 5_000;
const HIGH: u16 = 7_500;

fn total_memory() -> Option<u64> {
    static TOTAL: OnceLock<Option<u64>> = OnceLock::new();
    *TOTAL.get_or_init(layerwork_fs::physical_memory_bytes)
}

fn share(bytes: u64, total: u64) -> u16 {
    (u128::from(bytes) * u128::from(FULL))
        .div_ceil(u128::from(total))
        .min(u128::from(FULL)) as u16
}

fn allowance(total: Option<u64>, setting: Option<u16>) -> u64 {
    let Some(total) = total.filter(|&n| n > 0) else {
        return SolidBudget::REFERENCE_BYTES;
    };
    // One sixteenth leaves room for the desktop and slicer. Past 4 GiB
    // both face limits have already reached the project ceiling.
    let bytes = match setting {
        None => (total / 16).min(4 * GIB),
        Some(bps) => (u128::from(total) * u128::from(bps.min(FULL)) / u128::from(FULL)) as u64,
    };
    bytes.clamp(MIN_BYTES.min(total), total)
}

impl preferences::Defaults {
    pub(in crate::desktop) fn solid_budget(&self) -> SolidBudget {
        SolidBudget::from_bytes(allowance(total_memory(), self.geometry_memory_bps))
    }
}

fn amount(bytes: u64) -> String {
    if bytes < GIB {
        format!("{:.0} MiB", bytes as f64 / MIB as f64)
    } else {
        format!("{:.2} GiB", bytes as f64 / GIB as f64)
    }
}

fn faces(value: usize) -> String {
    if value < 1000 {
        value.to_string()
    } else {
        format!("{},{:03}", faces(value / 1000), value % 1000)
    }
}

/// Use the native egui slider for pointer capture, focus, keyboard controls
/// and accessibility. Only the rail is custom painted, below its handle.
fn gauge(ui: &mut Ui, bps: &mut u16, min: u16) -> egui::Response {
    ui.scope(|ui| {
        let slot = ui.painter().add(egui::Shape::Noop);
        ui.spacing_mut().slider_width = ui.available_width();
        ui.spacing_mut().slider_rail_height = 0.;
        ui.spacing_mut().interact_size.y = 38.;
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            state.bg_fill = PAPER;
            state.fg_stroke = egui::Stroke::new(3., INK);
        }
        let response = ui.add(
            egui::Slider::new(bps, min..=FULL)
                .show_value(false)
                .trailing_fill(false)
                .smart_aim(false)
                .handle_shape(egui::style::HandleShape::Circle),
        );
        let r = response.rect;
        let track = r.shrink2(vec2(r.height() / 2.5, 0.));
        let mut zones = Vec::new();
        let x = |bp: u16| {
            track.left()
                + track.width() * f32::from(bp.saturating_sub(min)) / f32::from((FULL - min).max(1))
        };
        for (from, to, color) in [
            (0, CAUTION, GREEN),
            (CAUTION, HIGH, AMBER),
            (HIGH, FULL, ACTION),
        ] {
            if to <= min {
                continue;
            }
            let y = track.center().y;
            zones.push(egui::Shape::rect_filled(
                Rect::from_min_max(egui::pos2(x(from), y - 6.), egui::pos2(x(to), y + 6.)),
                2,
                color,
            ));
        }
        for bp in (0..=FULL).step_by(500).filter(|bp| *bp >= min) {
            let h = if bp % 2500 == 0 { 8. } else { 4. };
            let y = track.center().y + 9.;
            zones.push(egui::Shape::line_segment(
                [egui::pos2(x(bp), y), egui::pos2(x(bp), y + h)],
                egui::Stroke::new(1., MUTED),
            ));
        }
        ui.painter().set(slot, egui::Shape::Vec(zones));
        response
    })
    .inner
}

pub(super) fn controls(ui: &mut Ui, setting: &mut Option<u16>) {
    ui.label(strong("Geometry memory", 25.));
    ui.label("Set the estimated working memory for each new join, cut, split or pattern step.");
    ui.add_space(14.);
    let Some(total) = total_memory() else {
        ui.label("Physical memory is unavailable. Using the standard 512 MiB estimate until Layerwork can detect this computer’s RAM.");
        if setting.is_some() && ui.button("Reset to automatic").clicked() {
            *setting = None;
        }
        return;
    };
    // Round the lower endpoint down to keep the 64 MiB floor reachable.
    let min = (u128::from(MIN_BYTES.min(total)) * u128::from(FULL) / u128::from(total)) as u16;
    let mut bps = setting
        .unwrap_or_else(|| share(allowance(Some(total), None), total))
        .clamp(min, FULL);
    egui::Frame::NONE
        .inner_margin(18)
        .corner_radius(12)
        .stroke(egui::Stroke::new(1., LINE))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                if ui.selectable_label(setting.is_none(), "Automatic").clicked() {
                    *setting = None;
                    bps = share(allowance(Some(total), None), total);
                }
                if ui.selectable_label(setting.is_some(), "Custom").clicked() {
                    *setting = Some(bps);
                }
                ui.add_space(8.);
                ui.label(RichText::new(format!("{} physical RAM", amount(total))).color(MUTED));
            });
            ui.add_space(12.);
            let label = ui.label(strong(amount(allowance(Some(total), *setting)), 32.));
            let slider = gauge(ui, &mut bps, min)
                .labelled_by(label.id)
                .on_hover_text("Drag to choose a share of this computer’s RAM. Use the arrow keys for smaller changes.");
            if slider.changed() {
                *setting = Some(bps);
            }
            ui.horizontal(|ui| {
                ui.label(amount(allowance(Some(total), Some(min))));
                ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.label(format!("{}  ·  100%", amount(total)));
                });
            });
            ui.add_space(10.);
            ui.horizontal_wrapped(|ui| {
                let mut pct = f64::from(bps) / 100.;
                let caption = ui.label("Share of RAM");
                if ui.add(egui::DragValue::new(&mut pct)
                    .range(f64::from(min) / 100. ..=100.)
                    .speed(0.1).max_decimals(2).suffix("%"))
                    .labelled_by(caption.id).changed() {
                    bps = ((pct * 100.).round() as u16).clamp(min, FULL);
                    *setting = Some(bps);
                }
                ui.label(RichText::new(format!(
                    "{} outside this allowance", amount(total - allowance(Some(total), *setting))
                )).color(MUTED));
            });
            ui.add_space(8.);
            let (color, message) = if bps >= HIGH {
                (ACTION, "High allowance. Leave enough RAM for the operating system and other apps.")
            } else if bps >= CAUTION {
                (INK, "This allowance covers at least half the computer’s RAM. Leave space for the slicer and other apps.")
            } else if setting.is_none() {
                (GREEN, "Automatic uses one sixteenth of this computer’s RAM, up to 4 GiB.")
            } else {
                (GREEN, "This allowance is less than half the computer’s RAM.")
            };
            ui.colored_label(color, message);
        });
    let bytes = allowance(Some(total), *setting);
    let budget = SolidBudget::from_bytes(bytes);
    ui.add_space(16.);
    ui.label(strong("Triangle limits per step", 22.));
    egui::Frame::NONE
        .inner_margin(12)
        .fill(INSET)
        .corner_radius(9)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(strong(faces(budget.input_triangles()), 21.));
                ui.label("combined input");
                ui.add_space(12.);
                ui.label(strong(faces(budget.output_triangles()), 21.));
                ui.label("result");
            });
        });
    if budget.input_triangles() == layerwork_domain::MAX_PROJECT_TRIANGLES {
        ui.label("At 4 GiB, both limits reach the project ceiling of 1,000,000 triangles.");
    }
    ui.add_space(6.);
    ui.label(RichText::new("This estimate does not reserve RAM or cap total app usage. Dense intersections have a separate limit. Large results may be stored as exact meshes without editable dimensions.").color(MUTED));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_computer_has_its_own_range_and_exact_full_scale() {
        for total in [
            32 * MIB,
            4 * GIB,
            16 * GIB,
            32_713_981_952,
            64 * GIB,
            256 * GIB,
            u64::MAX,
        ] {
            assert_eq!(allowance(Some(total), Some(FULL)), total);
            assert_eq!(allowance(Some(total), Some(u16::MAX)), total);
            assert_eq!(allowance(Some(total), Some(0)), MIN_BYTES.min(total));
            let middle = allowance(Some(total), Some(FULL / 2));
            assert_eq!(middle, (total / 2).max(MIN_BYTES.min(total)));
            assert!(allowance(Some(total), None) <= total);
            assert_eq!(share(total, total), FULL);
        }
        assert_eq!(allowance(Some(16 * GIB), None), GIB);
        assert_eq!(allowance(Some(64 * GIB), None), 4 * GIB);
        assert_eq!(allowance(None, Some(FULL)), SolidBudget::REFERENCE_BYTES);
        assert_eq!(allowance(Some(0), None), SolidBudget::REFERENCE_BYTES);
        assert_eq!(faces(1_000_000), "1,000,000");
        assert_eq!(faces(15_625), "15,625");
    }
}
