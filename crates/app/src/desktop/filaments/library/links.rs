//! Linked profiles pin both source revisions and a shared process.
//! Applying one always previews the change on the current build plate.
mod editor;
use super::*;
use crate::desktop::widgets::{hit, rect, rule, text, zone};
use layerwork_domain::Part;

#[derive(Clone, Copy)]
struct SelectedPin<'a> {
    part: &'a Part,
    number: Option<u8>,
}
impl<'a> SelectedPin<'a> {
    fn get(design: &'a Design, selected: usize) -> Option<Self> {
        let part = design.scene.parts.get(selected)?;
        matches!(part.shape, Shape::Pin(_)).then(|| Self {
            part,
            number: design.number(part),
        })
    }
    fn role(selection: Option<Self>) -> &'static str {
        if selection.is_some_and(|s| s.number.is_some()) {
            "Number inlay"
        } else {
            "Ring inlay"
        }
    }
}

#[derive(Default)]
pub(super) struct State {
    open: BTreeMap<String, bool>,
    models: BTreeMap<[String; 2], (Part, Option<u8>, Object)>,
}

impl Browser {
    pub(in crate::desktop::filaments) fn open_link(&mut self, link: &Link) {
        self.select(&link.members[0]);
        self.linked = true;
        self.links.open.insert(link.id.clone(), true);
    }
}

fn title(f: &Filament) -> &str {
    let shade = shade(f);
    if shade == f.color {
        product(f)
    } else {
        shade
    }
}

fn pair_name(pair: [&Filament; 2]) -> String {
    format!("{} + {}", title(pair[0]), title(pair[1]))
}

fn pair_dots(ui: &Ui, r: Rect, pair: [&Filament; 2], radius: f32) {
    for (i, f) in pair.into_iter().enumerate() {
        let p = r.left_center() + vec2(radius * (1. + i as f32 * 1.96), 0.);
        ui.painter()
            .circle_stroke(p, radius + 0.6, Stroke::new(1.2, Color32::WHITE));
        ui.painter().circle_filled(p, radius, color(f));
        ui.painter()
            .circle_stroke(p, radius, Stroke::new(1., Color32::from_black_alpha(24)));
    }
}

fn compare(ui: &Ui, area: Rect, pair: [&Filament; 2], bed: bool, pin: Option<SelectedPin<'_>>) {
    let n = if bed { 5 } else { 4 };
    let h = area.height() / n as f32;
    let w = area.width();
    let size = if w < 410. {
        14.
    } else if w < 565. {
        17.
    } else {
        20.
    };
    let offset = [0., w * 0.272, w * 0.636, w];
    let cell = |col: usize, row: usize| {
        rect(
            area,
            offset[col],
            h * row as f32,
            offset[col + 1] - offset[col],
            h,
        )
    };
    ui.painter()
        .rect_filled(rect(area, 0., 0., w, h), 5., skin::INSET);
    ui.painter().rect_stroke(
        area,
        6.,
        Stroke::new(1.25, skin::LINE),
        egui::StrokeKind::Inside,
    );
    for x in [offset[1], offset[2]] {
        rule(ui, area.min + vec2(x, 0.), area.left_bottom() + vec2(x, 0.));
    }
    let margin = vec2(if w < 430. { 6. } else { 16. }, 0.);
    for (i, label) in ["Assignment", "Nozzle", "Bed range", "Outer wall"]
        .iter()
        .enumerate()
    {
        if i == 2 && !bed {
            continue;
        }
        let k = if i == 3 { n - 1 } else { i + 1 };
        rule(ui, cell(0, k).left_top(), cell(2, k).right_top());
        text(
            ui,
            cell(0, k).shrink2(margin),
            Align::Min,
            label,
            skin::bold(size),
            skin::INK,
        );
    }
    for (j, f) in pair.into_iter().enumerate() {
        let c = j + 1;
        let x = f.properties();
        let header = cell(c, 0).shrink2(margin);
        let square = size * 1.18;
        let spot = Rect::from_center_size(
            header.left_center() + vec2(square / 2., 0.),
            vec2(square, square),
        );
        ui.painter().rect_filled(spot, 5., color(f));
        ui.painter().rect_stroke(
            spot,
            5.,
            Stroke::new(1., Color32::from_black_alpha(24)),
            egui::StrokeKind::Inside,
        );
        text(
            ui,
            Rect::from_min_max(header.min + vec2(square + 8., 0.), header.max),
            Align::Min,
            product(f),
            skin::bold(size),
            skin::INK,
        );
        ui.interact(cell(c, 0), ui.id().with(("source", c)), Sense::hover())
            .on_hover_text(format!("{} · {} · {}", f.name, f.color, short(&f.id)));
        let value = |row: usize, label: &str| {
            text(
                ui,
                cell(c, row).shrink2(margin),
                Align::Min,
                label,
                skin::regular(size),
                skin::INK,
            )
        };
        value(
            1,
            if j == 0 {
                "Pin body"
            } else {
                SelectedPin::role(pin)
            },
        );
        let nozzle = if x.tuning.first_nozzle_c == f.nozzle_c {
            format!("{} °C", f.nozzle_c)
        } else {
            format!("{} / {} °C", x.tuning.first_nozzle_c, f.nozzle_c)
        };
        value(2, &nozzle);
        if bed {
            value(
                3,
                &x.claims
                    .bed
                    .map_or_else(|| "Unknown".into(), |r| format!("{}–{} °C", r.min, r.max)),
            );
        }
        value(
            n - 1,
            &x.wall_limit_mm_s
                .map_or_else(|| "Unknown".into(), |v| format!("{v} mm/s")),
        );
    }
}

impl State {
    fn preview(&mut self, ui: &Ui, area: Rect, pin: Option<SelectedPin<'_>>, pair: [&Filament; 2]) {
        if !ui.is_rect_visible(area) {
            return;
        }
        if let Some(SelectedPin { part: p, number }) = pin {
            let colors = pair.map(|f| f.color.clone());
            if !self
                .models
                .get(&colors)
                .is_some_and(|(old, n, _)| old == p && *n == number)
            {
                self.models.remove(&colors);
                if let Ok((body, inlay)) = crate::materials::pin_meshes(p, number) {
                    let mut model = Object::new(p.name.clone(), p.id.clone(), body);
                    model.paint(&colors[0], Some((inlay, &colors[1])));
                    if self.models.len() >= 24 {
                        self.models.clear();
                    }
                    self.models
                        .insert(colors.clone(), (p.clone(), number, model));
                }
            }
            if let Some((_, _, object)) = self.models.get(&colors) {
                crate::viewport::thumbnail(ui, area, std::slice::from_ref(object));
                return;
            }
        }
        // No selected pin to model. Show the two actual feedstocks instead.
        let h = (area.width() * 0.64).min(area.height() * 0.7);
        for (i, f) in pair.iter().enumerate() {
            let center = area.center() + vec2((i as f32 - 0.5) * h * 0.68, 0.);
            spool::paint(
                ui,
                Rect::from_center_size(center, vec2(h * 0.69, h)),
                color(f),
            );
        }
    }
}

fn shared(ui: &Ui, area: Rect, l: &Link) {
    text(
        ui,
        rect(area, 4., 0., area.width(), 42.),
        Align::Min,
        "Shared settings",
        skin::bold(24.),
        skin::INK,
    );
    let table = rect(area, 0., 54., area.width(), 123.);
    ui.painter().rect_stroke(
        table,
        8.,
        Stroke::new(1.25, skin::LINE),
        egui::StrokeKind::Inside,
    );
    rule(ui, table.left_center(), table.right_center());
    let w = area.width();
    let temperature = if l.first_bed == l.bed {
        format!("{} °C", l.bed)
    } else {
        format!("{} / {} °C", l.first_bed, l.bed)
    };
    for (i, (key, value)) in [
        ("Bed", temperature),
        ("Outer wall", format!("{} mm/s", l.process.outer_mm_s)),
    ]
    .into_iter()
    .enumerate()
    {
        let y = i as f32 * 61.;
        let size = if w > 350. { 21. } else { 18. };
        text(
            ui,
            rect(table, 15., y, w * 0.42, 61.),
            Align::Min,
            key,
            skin::bold(size),
            skin::INK,
        );
        text(
            ui,
            rect(table, w * 0.47, y, w * 0.53 - 8., 61.),
            Align::Min,
            &value,
            skin::regular(size),
            skin::INK,
        );
    }
}

impl App {
    pub(super) fn linked_cards(
        &mut self,
        ui: &mut Ui,
        v: &LibraryView<'_>,
        f: &Filament,
        links: &[&Link],
    ) {
        let width = ui.available_width();
        let heading = format!("Profiles using {}", title(f));
        let new = |ui: &mut Ui| skin::action(ui, "Link filaments", "plus", 0., 48., true).clicked();
        let link = if width < 600. {
            ui.label(skin::strong(heading, 24.));
            new(ui)
        } else {
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(width - 225., 48.),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_min_width(width - 225.);
                        ui.add(egui::Label::new(skin::strong(heading, 31.)).truncate());
                    },
                );
                ui.with_layout(Layout::right_to_left(Align::Center), new)
                    .inner
            })
            .inner
        };
        if link {
            self.filaments.start_link(&f.id, v.printer, v.process());
        }
        ui.add_space(7.);
        if links.is_empty() {
            ui.label("No linked profiles use this revision. Link two spools to compare settings.");
        }
        for (i, l) in links.iter().enumerate() {
            let Ok(pair) = l.sources(&v.stock.profiles) else {
                continue;
            };
            ui.push_id(&l.id, |ui| {
                let part = v.design.and_then(|d| SelectedPin::get(d, self.selected));
                let mut open = *self
                    .filaments
                    .browser
                    .links
                    .open
                    .entry(l.id.clone())
                    .or_insert(i == 0);
                let border = Stroke::new(1.2, skin::BORDER);
                let frame = egui::Frame::new().corner_radius(11.).stroke(border);
                frame.show(ui, |ui| {
                    let w = ui.available_width();
                    let compact = w < 650.;
                    let (r, _) = ui.allocate_exact_size(
                        vec2(w, if compact { 60. } else { 72. }),
                        Sense::hover(),
                    );
                    ui.painter().rect_filled(
                        r,
                        egui::CornerRadius {
                            nw: 11,
                            ne: 11,
                            sw: 0,
                            se: 0,
                        },
                        skin::INSET,
                    );
                    let size = if compact { 20. } else { 28. };
                    pair_dots(
                        ui,
                        rect(r, if compact { 9. } else { 20. }, 0., 70., r.height()),
                        pair,
                        if compact { 10. } else { 15. },
                    );
                    let name = pair_name(pair);
                    let tx = if compact { 58. } else { 97. };
                    let edit = if compact {
                        rect(r, w - 86., 8., 78., 44.)
                    } else {
                        rect(r, w - 136., 13., 116., 46.)
                    };
                    let toggle = r.with_max_x(edit.left() - 6.);
                    let title = rect(r, tx, 0., (toggle.width() - tx - 48.).max(0.), r.height());
                    text(ui, title, Align::Min, &name, skin::bold(size), skin::INK);
                    let button = hit(ui, "expand", toggle, &name);
                    if button.clicked() {
                        open = !open;
                        self.filaments.browser.links.open.insert(l.id.clone(), open);
                    }
                    skin::paint_icon(
                        ui,
                        toggle.right_center() - vec2(23., 0.),
                        if open { "chevron-up" } else { "chevron-down" },
                        27.,
                        skin::INK,
                    );
                    if button.has_focus() {
                        ui.painter().rect_stroke(
                            toggle,
                            9.,
                            Stroke::new(2., skin::ACTION),
                            egui::StrokeKind::Inside,
                        );
                    }
                    let mut edit_ui = zone(ui, "edit", edit);
                    if skin::action(
                        &mut edit_ui,
                        "Edit",
                        if compact { "" } else { "pencil" },
                        edit.width(),
                        edit.height(),
                        false,
                    )
                    .clicked()
                    {
                        self.filaments.edit_link(l);
                    }
                    if !open {
                        return;
                    }
                    let state = &mut self.filaments.browser.links;
                    let (row, _) = ui.allocate_exact_size(
                        vec2(
                            w,
                            if w >= 975. {
                                238.
                            } else if w >= 630. {
                                437.
                            } else {
                                596.
                            },
                        ),
                        Sense::hover(),
                    );
                    if w >= 975. {
                        compare(ui, rect(row, 22., 13., w * 0.414, 188.), pair, false, part);
                        let left = w * 0.445;
                        let right = w * 0.665;
                        for x in [left, right] {
                            rule(ui, row.min + vec2(x, 9.), row.left_bottom() + vec2(x, -4.));
                        }
                        state.preview(ui, rect(row, left, -20., right - left, 257.), part, pair);
                        shared(ui, rect(row, right + 18., 13., w - right - 38., 189.), l);
                    } else {
                        compare(ui, rect(row, 9., 0., w - 18., 184.), pair, false, part);
                        if w >= 630. {
                            state.preview(ui, rect(row, 0., 195., w * 0.42, 225.), part, pair);
                            shared(ui, rect(row, w * 0.42, 209., w * 0.58 - 20., 185.), l);
                        } else {
                            state.preview(ui, rect(row, 0., 194., w, 196.), part, pair);
                            shared(ui, rect(row, 10., 398., w - 20., 185.), l);
                        }
                    }
                    self.link_controls(ui, v, l);
                });
            });
        }
    }
}

impl App {
    fn link_controls(&mut self, ui: &mut Ui, v: &LibraryView<'_>, link: &Link) {
        let Some(design) = v.design else { return };
        let selected = self.selected;
        let pin = SelectedPin::get(design, selected).is_some();
        let any_pins = design
            .scene
            .parts
            .iter()
            .any(|part| matches!(part.shape, Shape::Pin(_)));
        let reason = if !link.members.iter().all(|id| v.stock.is_available(id)) {
            Some("Restore the spools in Colors & trays or choose current revisions.")
        } else if v.printer != link.printer {
            Some("Switch to the printer saved with this link.")
        } else if link
            .process
            .validate_for(v.hardware.get(link.printer))
            .is_err()
            || !v.stock.processes.contains(&link.process)
            || link.validate(&v.stock.profiles).is_err()
        {
            Some("Choose a saved process for this nozzle and build plate.")
        } else if !any_pins {
            Some("This profile applies to pins. Choose a plate with pins in Models.")
        } else {
            None
        };
        egui::Frame::new().inner_margin(12).show(ui, |ui| {
            if let Some(reason) = reason {
                ui.weak(reason);
                return;
            }
            ui.horizontal_wrapped(|ui| {
                for (label, all) in [("Apply to selected", false), ("Apply to all pins", true)] {
                    if ui
                        .add_enabled_ui(all || pin, |ui| skin::action(ui, label, "", 0., 44., !all))
                        .inner
                        .on_disabled_hover_text("Select a pin in Models first.")
                        .clicked()
                    {
                        let id = link.id.clone();
                        self.stage("Preview linked filaments", move |b| {
                            b.link_preview(&id, selected, false, all)
                        });
                    }
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pair_entry_points_keep_saved_revisions_and_legacy_observations() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let b = Bench::create(&temp.path().join("joint"), true, temp.path())?;
        let [a, c] = example_filaments();
        let a = b.save_profile(a)?;
        let c = b.save_profile(c)?;
        let mut editor = Editor::default();
        editor.start_link(
            &a,
            b.design.scene.printer,
            b.design.process.clone().unwrap_or_default(),
        );
        assert_eq!(editor.link.members, [a.clone(), String::new()]);
        editor.link.members[1] = c;
        editor.link.rationale = "Reviewed the common bed and wall speed".into();
        editor.link.confirmed = true;
        let link = b.save_link(editor.link.clone())?;
        editor.edit_link(&link);
        assert!(!editor.link.confirmed);
        assert!(link.confirmed);
        editor.saved(Saved::Link(link.clone()));
        assert!(editor.browser.linked && editor.browser.selected == a);
        let pin = SelectedPin::get(&b.design, 0).unwrap();
        let printed = Observation {
            joint: Some(Joint::from_part(pin.part, pin.number)?),
            author: "Maker".into(),
            ..Default::default()
        };
        let test = MaterialTest {
            profile_id: None,
            link_id: Some(link.id.clone()),
            process_id: link.process.id.clone(),
            printer: printer_name(&link.printer).into(),
            nozzle_mm: 0.4,
            surface: SURFACE.into(),
            outcome: "success".into(),
            notes: "Bond held".to_string(),
            details: serde_json::to_vec(&printed)?,
        };
        b.lib.record_material_test(&test, None)?;
        editor.edit_link(&link);
        editor.link.bed += 1;
        assert_eq!(Stock::read(&b)?.links(), &[link]);
        assert_eq!(b.lib.material_tests()?[0].test, test);
        Ok(())
    }
}
