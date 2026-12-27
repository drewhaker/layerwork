//! Add and revise a filament without losing the shelf or publishing a
//! partially edited draft. Only Save on the review step touches the library.
use super::*;
use crate::assistant::ScannedColor;
use crate::skin;
use egui::{vec2, Align, Align2, Layout, Rect, Sense, Stroke, Ui};

mod illustrations;
mod preview;

#[derive(Clone, Copy, Default, Hash, PartialEq)]
enum Step {
    #[default]
    Method,
    Details,
    Review,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Method {
    #[default]
    Scan,
    Manual,
}

#[derive(Default)]
pub(super) struct Wizard {
    step: Step,
    method: Method,
    photo: usize,
    scanned_color: Option<ScannedColor>,
    preview: Option<Result<media::Still, String>>,
    reset_scroll: bool,
}

impl Wizard {
    pub(super) fn manual() -> Self {
        Self {
            step: Step::Details,
            method: Method::Manual,
            reset_scroll: true,
            ..Default::default()
        }
    }

    pub(super) fn scanned(scanned_color: Option<ScannedColor>) -> Self {
        Self {
            step: Step::Review,
            scanned_color,
            reset_scroll: true,
            ..Default::default()
        }
    }

    // A scan only suggests a starting swatch. Once the user edits it,
    // never attribute their choice to the photo, even on a later step.
    pub(super) fn color_evidence(&mut self, current: &str) -> Option<&str> {
        if self
            .scanned_color
            .as_ref()
            .is_some_and(|c| !c.hex.eq_ignore_ascii_case(current))
        {
            self.scanned_color = None;
        }
        self.scanned_color.as_ref().map(|c| c.evidence.as_str())
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.reset_scroll = true;
    }
}

fn stepper(ui: &mut Ui, step: Step) {
    let width = ui.available_width();
    let compact = width < 540. || ui.ctx().screen_rect().height() < 800.;
    let (row, _) =
        ui.allocate_exact_size(vec2(width, if compact { 35. } else { 48. }), Sense::hover());
    let span = width.min(750.) / 3.;
    let radius = if compact { 13. } else { 19. };
    let size = if compact {
        (span / 7.).clamp(12., 17.)
    } else {
        21.
    };
    let mut last = None;
    for (i, label) in ["Method", "Details", "Review"].iter().enumerate() {
        let center = row.center() + vec2((i as f32 - 1.) * span, 0.);
        let active = i == step as usize;
        let done = i < step as usize;
        let ink = if active { skin::ACTION } else { skin::INK };
        let font = if done || active {
            skin::bold(size)
        } else {
            skin::regular(size)
        };
        let gap = if compact { 5. } else { 12. };
        let label_width = ui.fonts(|f| {
            f.layout_no_wrap(label.to_string(), font.clone(), ink)
                .size()
                .x
        });
        let circle = center - vec2(0.5 * (label_width + gap), 0.);
        let p = ui.painter();
        if let Some(x) = last {
            let right = circle.x - radius - gap;
            if right - x > 4. {
                p.hline(x..=right, center.y, Stroke::new(1.5, skin::BORDER));
            }
        }
        let fill = match (active, step) {
            (true, Step::Method) => skin::AMBER,
            (true, _) => skin::ACTION,
            _ => skin::PAPER,
        };
        p.circle(
            circle,
            radius,
            fill,
            Stroke::new(1.5, if active { fill } else { skin::BORDER }),
        );
        if done {
            skin::paint_icon(ui, circle, "check", radius * 1.3, skin::INK);
        } else {
            let color = if fill == skin::ACTION {
                Color32::WHITE
            } else {
                skin::INK
            };
            p.text(
                circle,
                Align2::CENTER_CENTER,
                i + 1,
                skin::bold(size),
                color,
            );
        }
        let rect = p.text(
            circle + vec2(radius + gap, 0.),
            Align2::LEFT_CENTER,
            label,
            font,
            ink,
        );
        last = Some(rect.right() + gap);
    }
}

#[derive(Default, PartialEq)]
enum Intent {
    #[default]
    None,
    Back,
    Dismiss,
    Next,
    ChoosePhoto,
}

impl Editor {
    fn title(&self) -> &'static str {
        if self.parent.is_some() {
            "Edit filament"
        } else {
            "Add filament"
        }
    }

    fn duplicate_of<'a>(&self, stock: &'a Stock, profile: &Filament) -> Option<&'a ProfileRecord> {
        let parent = self
            .parent
            .as_ref()
            .and_then(|id| stock.revisions.iter().find(|r| &r.id == id));
        let product = self.properties.claims.product.trim();
        stock.revisions.iter().find(|row| {
            let other = &stock.profiles[&row.id];
            parent.is_none_or(|p| p.filament_id != row.filament_id)
                && (profile.name.trim().eq_ignore_ascii_case(other.name.trim())
                    || (!product.is_empty()
                        && product.eq_ignore_ascii_case(&other.properties().claims.product)
                        && profile.color.eq_ignore_ascii_case(&other.color)))
        })
    }

    fn profile_body(&mut self, ui: &mut Ui, v: &LibraryView<'_>) -> bool {
        let review = self.wizard.step == Step::Review;
        let width = ui.available_width();
        let wide = width >= 864.;
        let heading = match (review, self.label_count() > 0) {
            (false, _) => "Enter filament details",
            (true, true) => "Check the label before saving",
            (true, false) => "Review filament details",
        };
        ui.label(skin::strong(heading, if wide { 34. } else { 25. }));
        if let Some(id) = &self.parent {
            ui.weak(format!(
                "Based on {}. Saving creates a new revision.",
                v.stock.name(id)
            ));
        }
        let mut pick = false;
        if wide {
            ui.horizontal_top(|ui| {
                let left = width * 0.505;
                ui.allocate_ui_with_layout(vec2(left, 0.), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(left);
                    self.visual(
                        ui,
                        if ui.ctx().screen_rect().height() < 800. {
                            350.
                        } else {
                            410.
                        },
                        review,
                    );
                    pick = self.label_details(ui);
                });
                ui.add_space(7.);
                ui.separator();
                ui.add_space(7.);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    self.profile_fields(ui, v, review);
                });
            });
        } else {
            self.visual(ui, if width < 540. { 245. } else { 290. }, review);
            self.profile_fields(ui, v, review);
            pick = self.label_details(ui);
        }
        pick
    }

    fn validate_review(&mut self, ui: &mut Ui, stock: &Stock) -> bool {
        // The range fields show their own error. Adding another widget here
        // changes the form's identity while the user is editing a value.
        if self.temperature_range_error().is_some() {
            return false;
        }
        let profile = self.reviewed_filament();
        if let Err(error) = profile.check() {
            ui.colored_label(ui.visuals().error_fg_color, error.to_string());
            return false;
        }
        let Some(row) = self.duplicate_of(stock, &profile) else {
            self.duplicate = false;
            return true;
        };
        let name = stock.name(&row.id);
        let compact = ui.available_width() < 740.;
        ui.horizontal_wrapped(|ui| {
            let title = format!("Possible duplicate · {name}");
            let width = if compact {
                ui.available_width()
            } else {
                ui.available_width() - 504.
            };
            ui.allocate_ui_with_layout(
                vec2(width, 32.),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.add(egui::Label::new(&title).truncate())
                        .on_hover_text(&name);
                },
            );
            if ui
                .button(if compact {
                    "Add revision"
                } else {
                    "Save as its next revision"
                })
                .clicked()
            {
                self.parent = Some(row.id.clone());
            }
            ui.checkbox(
                &mut self.duplicate,
                if compact {
                    "Separate spool"
                } else {
                    "Save as a separate spool"
                },
            );
        });
        self.duplicate
    }

    fn footer(&self, ui: &mut Ui, can_continue: bool) -> Intent {
        let step = self.wizard.step;
        let cancel = step == Step::Method || (step == Step::Details && self.parent.is_some());
        let action = match step {
            Step::Method if self.wizard.method == Method::Scan => "Add photos",
            Step::Method => "Enter details",
            Step::Details => "Review filament",
            Step::Review => "Save filament",
        };
        ui.separator();
        let compact = ui.available_width() < 460.;
        let h = if compact { 44. } else { 54. };
        let mut intent = Intent::None;
        ui.horizontal(|ui| {
            if skin::action(
                ui,
                if cancel { "Cancel" } else { "Back" },
                if compact || cancel { "" } else { "arrow-left" },
                if compact { 82. } else { 138. },
                h,
                false,
            )
            .clicked()
            {
                intent = if cancel {
                    Intent::Dismiss
                } else {
                    Intent::Back
                };
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled_ui(can_continue, |ui| {
                        let width = if compact { 180. } else { 262. };
                        if step == Step::Review {
                            skin::action(ui, action, "", width, h, true)
                        } else {
                            skin::forward(ui, action, width, h)
                        }
                        .clicked()
                    })
                    .inner
                {
                    intent = Intent::Next;
                }
            });
        });
        intent
    }

    fn dialog(
        &mut self,
        ctx: &egui::Context,
        v: &LibraryView<'_>,
        blocked: bool,
        failure: Option<&str>,
    ) -> Intent {
        let step = self.wizard.step;
        let screen = ctx.screen_rect().size();
        let compact = screen.x < 680. || screen.y < 800.;
        let margin = if compact { 12 } else { 34 };
        let width = (screen.x - 2. * margin as f32 - 28.).min(if step == Step::Method {
            1220.
        } else {
            1060.
        });
        // Reserve room for both printed ranges so expanding them keeps the
        // print settings disclosure in view without shifting the dialog.
        let height = (screen.y - 48.).min(if step == Step::Method { 728. } else { 766. });
        let offset = ((screen.y - height - 64.) / 2.).clamp(0., 95.);
        let id = egui::Id::new("filament-wizard");
        let frame =
            egui::Frame::window(&ctx.style()).inner_margin(egui::Margin::symmetric(margin, 16));
        let mut intent = Intent::None;
        let modal = egui::Modal::new(id)
            .area(egui::Modal::default_area(id).anchor(Align2::CENTER_CENTER, vec2(0., offset)))
            .frame(frame)
            .backdrop_color(Color32::from_rgba_unmultiplied(63, 29, 20, 45))
            .show(ctx, |ui| {
                if blocked {
                    ui.disable();
                }
                ui.set_width(width);
                ui.set_height(height);
                ui.spacing_mut().item_spacing.y = if compact { 5. } else { 8. };
                ui.horizontal(|ui| {
                    ui.label(skin::strong(self.title(), if compact { 26. } else { 40. }));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(skin::icon("x", 29.)).frame(false))
                            .on_hover_text("Close without saving")
                            .clicked()
                        {
                            intent = Intent::Dismiss;
                        }
                    });
                });
                stepper(ui, step);
                if step != Step::Method {
                    ui.separator();
                }
                // Reserve real space for validation and any duplicate decision
                // before sizing the scroll area, even on a short display.
                if let Some(message) = failure {
                    ui.add(
                        egui::Label::new(RichText::new(message).color(ui.visuals().error_fg_color))
                            .truncate(),
                    )
                    .on_hover_text(message);
                }
                let can_continue = step != Step::Review || self.validate_review(ui, v.stock);
                let footer = if compact { 67. } else { 84. };
                let remaining = (ui.available_height() - footer).max(75.);
                let mut scroll = egui::ScrollArea::vertical()
                    .id_salt(step)
                    .auto_shrink([false, false])
                    .max_height(remaining);
                if std::mem::take(&mut self.wizard.reset_scroll) {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(ui, |ui| {
                    if step == Step::Method {
                        illustrations::choices(ui, &mut self.wizard.method, remaining);
                    } else if self.profile_body(ui, v) {
                        intent = Intent::ChoosePhoto;
                    }
                });
                let footer = self.footer(ui, can_continue);
                if footer != Intent::None {
                    intent = footer;
                }
            });
        if blocked {
            Intent::None
        } else if modal.should_close() {
            Intent::Dismiss
        } else {
            intent
        }
    }
}

impl App {
    pub(super) fn profile_ui(&mut self, ctx: &egui::Context, v: &LibraryView<'_>) {
        if self.assistant.scanning() || self.manage_account || self.assistant.welcome {
            return;
        }
        let editor = &mut self.filaments;
        let step = editor.wizard.step;
        let failure = self.error.then_some(self.status.as_str());
        match editor.dialog(ctx, v, self.busy || self.picker.is_some(), failure) {
            Intent::Dismiss => {
                editor.tab = Tab::Library;
                editor.labels.clear();
                editor.scans.clear();
                editor.wizard = Wizard::default();
            }
            Intent::Back => {
                editor.wizard.go(if step == Step::Review {
                    Step::Details
                } else {
                    Step::Method
                });
            }
            Intent::Next => match step {
                Step::Method if editor.wizard.method == Method::Scan => self.start_library_scan(),
                Step::Method => editor.wizard.go(Step::Details),
                Step::Details => editor.wizard.go(Step::Review),
                Step::Review => self.save_reviewed_filament(v.stock),
            },
            Intent::ChoosePhoto => self.pick(ctx, Pick::Label),
            Intent::None => {
                if !self.busy && self.picker.is_none() && step == Step::Review {
                    self.load_label_preview();
                }
            }
        }
    }

    fn save_reviewed_filament(&mut self, stock: &Stock) {
        let e = &self.filaments;
        let range_error = e.temperature_range_error();
        let mut profile = e.reviewed_filament();
        library::inheritance::prepare_color(stock, &mut profile);
        let parent = e.parent.clone();
        let labels = e.labels.clone();
        let scans = e.scans.clone();
        self.library_job("Save filament profile", move |b| {
            if let Some(error) = range_error {
                anyhow::bail!("{error}");
            }
            profile.check()?;
            if let Some(properties) = &mut profile.settings {
                anyhow::ensure!(
                    properties.labels.len() + labels.len() + scans.len() <= 8,
                    "Use up to eight label photos"
                );
                for bytes in scans {
                    let id = b.lib.save_reviewed_label(&bytes)?;
                    if !properties.labels.contains(&id) {
                        properties.labels.push(id);
                    }
                }
            }
            // New spools appear on the shelf. Revising a saved profile keeps
            // its inventory state, including imported and archived spools.
            let id = b.save_revision(profile, parent.as_deref(), &labels)?;
            Ok(Notice {
                saved: Some(Saved::Profile(id)),
                ..note("Profile revision saved")
            })
        });
    }
}

#[cfg(test)]
mod range_edit_tests {
    use super::*;

    #[test]
    fn review_range_edit_keeps_form_identity_across_intermediate_digits() {
        let stock = Stock {
            shelf: crate::colors::Shelf {
                spools: Default::default(),
                representatives: Default::default(),
                eligible: Default::default(),
            },
            trays: Default::default(),
            profiles: Default::default(),
            revisions: vec![],
            processes: vec![],
            links: vec![],
        };
        let ctx = egui::Context::default();
        let mut editor = Editor::default();
        let mut first_id = None;
        for (maximum, expected) in [(250., true), (2., false), (23., false), (235., true)] {
            editor.properties.claims.nozzle = Some(Range {
                min: 220.,
                max: maximum,
            });
            let _ = ctx.run(Default::default(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    assert_eq!(editor.validate_review(ui, &stock), expected);
                    let form_id = ui.next_auto_id();
                    if let Some(first_id) = first_id {
                        assert_eq!(form_id, first_id);
                    } else {
                        first_id = Some(form_id);
                    }
                });
            });
        }
    }
}
