//! An offline walkthrough. Closing to try a step keeps it bookmarked until
//! Finish or exit. The guide never needs a project, account or worker.
mod illustrations;

use super::widgets::{item, popup, rule, zone};
use crate::skin::{self, bold, regular, ACTION, INK, LINE, MUTED};
use eframe::egui::{self, vec2, Align, Color32, Key, Layout, Modifiers, Rect, Ui};

#[derive(Default)]
pub(super) struct Tutorial {
    pub(super) open: bool,
    pub(super) temperature: Option<usize>,
    page: usize,
    reset_scroll: bool,
}

struct Lesson {
    topic: &'static str,
    icon: &'static str,
    title: &'static str,
    instructions: [&'static str; 2],
    tip: &'static str,
}

const LESSONS: &[Lesson] = &[
    Lesson {
        topic: "Printer setup",
        icon: "printer",
        title: "Your first 3MF",
        instructions: [
            "Make a small block and save a file for Bambu Studio. You can follow along offline without a printer or account.",
            "Have a printer? Open *Printers*. Pick the printer, nozzle and build surface, then choose *Save changes* before creating a project.",
        ],
        tip: "Close this guide to try a step. Help or F1 brings you back here.",
    },
    Lesson {
        topic: "Projects",
        icon: "circle-plus",
        title: "Start with a blank plate",
        instructions: [
            "Choose *Create new* if the project form isn’t already open. Name the project *Fit test*.",
            "Keep *Blank project* selected and choose *Create project*. Look for an empty grid in Models.",
        ],
        tip: "Already have a file? Choose Start from a model to begin with an STL, 3MF or STEP file.",
    },
    Lesson {
        topic: "Parts",
        icon: "box",
        title: "Make a block",
        instructions: [
            "In Models, open *Part* and choose *Create a part*. Keep *Block* selected and choose *Preview new part*.",
            "Drag to look around the block and scroll to zoom. Choose *Apply preview* to add it to your draft.",
        ],
        tip: "To add an existing model instead, press Alt+5 for Import part and double-click a file to preview it.",
    },
    Lesson {
        topic: "Placement",
        icon: "move",
        title: "Center the block",
        instructions: [
            "Select the block and choose *Move*. Drag in the top view or choose *Center on plate*.",
            "Keep the part inside the grid and clear of other parts. Choose *Apply move* to keep the new position.",
        ],
        tip: "To resize it, change Scale, choose Preview edit and check the new dimensions before applying.",
    },
    Lesson {
        topic: "Filaments",
        icon: "spool",
        title: "Choose a color",
        instructions: [
            "Keep *Generic PLA* or add a spool. In *Filaments*, choose *Add new*, *Enter manually*, then *Enter details*.",
            "Set the color and temperatures. Choose *Review filament*, then *Save filament*. In *Models*, select the block and pick the spool under *Material*.",
        ],
        tip: "For stripes, open the part’s … menu under Parts on plate and choose Split into colors.",
    },
    Lesson {
        topic: "Assistant",
        icon: "sparkles",
        title: "Ask for an edit",
        instructions: [
            "This step is optional. Press *Alt+3* for Assistant. Use the account menu to choose ChatGPT, Gemini or Claude.",
            "Try “Make this block 20 mm wide.” *Enter* sends your message and project context to the selected provider. Check the proposed size before choosing *Apply preview*.",
        ],
        tip: "Skip sensitive projects. Use Shift+Enter for a new line or stay offline and edit Dimensions yourself.",
    },
    Lesson {
        topic: "Plates",
        icon: "layout-grid",
        title: "Check the fit",
        instructions: [
            "One plate is enough. Choose *View all plates* in Models to check the fit. Open a plate or press *Esc* to return.",
            "Need more room? Choose *+* beside the plate selector. Back on plate 1, select a part. Choose *View all plates*, open *Advanced settings*, then choose *Move selection to plate 2*.",
        ],
        tip: "A checkpoint saves the whole project, including parts and colors across all plates.",
    },
    Lesson {
        topic: "History",
        icon: "git-branch",
        title: "Save a checkpoint",
        instructions: [
            "Choose *Save checkpoint*, name it *First block* and confirm. Press *Alt+4* for History to inspect an earlier checkpoint.",
            "Choose *Back to latest* to return. To try a different size while keeping the original, use *+* beside *Branches* to start a branch.",
        ],
        tip: "Save another checkpoint after an edit so you can compare both versions later.",
    },
    Lesson {
        topic: "Studio & export",
        icon: "file-output",
        title: "Export your 3MF",
        instructions: [
            "Choose *Open in Studio* or press *Alt+S*. Select the plates to include. Check the printer, fit, materials and any warnings.",
            "Choose *Save 3MF only* (*Save 3MF* on small screens). Open *File details* in *Export history* to find it. *Reproduce 3MF* saves a verified copy.",
        ],
        tip: "Generate and open launches Bambu Studio. Check your hardware and spools before slicing.",
    },
];

impl Tutorial {
    pub(super) fn show(&mut self, ctx: &egui::Context) {
        if !self.open {
            return;
        }
        let screen = ctx.screen_rect().size();
        let compact = screen.x < 790. || screen.y < 650.;
        let margin = if compact { 12 } else { 24 };
        let max_height = if compact && screen.x >= 650. {
            460.
        } else {
            590.
        };
        let size = (screen - vec2(1., 1.) * (margin as f32 * 2. + 24.)).min(vec2(896., max_height));
        let frame = egui::Frame::window(&ctx.style()).inner_margin(margin);
        let id = egui::Id::new("tutorial");
        // Center from this frame's size. The default center anchor uses the
        // previous size and can leave the footer offscreen after a resize.
        let offset = (screen - size - frame.total_margin().sum()) * 0.5;
        let area = egui::Modal::default_area(id)
            .anchor(egui::Align2::LEFT_TOP, offset)
            .constrain(false);
        let dialog = egui::Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::from_rgba_unmultiplied(63, 29, 20, 65))
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                let last = self.page + 1 == LESSONS.len();
                let mut page = self.page;
                self.header(ui, compact, &mut page);
                let body = ui.available_rect_before_wrap();
                let footer = body.with_min_y(body.bottom() - if compact { 44. } else { 52. });
                let mut content = body.with_max_y(footer.top() - 24.);
                if !compact {
                    content.min.y += 10.;
                    let mut topics = zone(ui, "topics", content.with_max_x(content.left() + 200.));
                    self.topics(&mut topics, &mut page);
                    let divider = content.left() + 220.;
                    rule(
                        ui,
                        egui::pos2(divider, content.top()),
                        egui::pos2(divider, content.bottom()),
                    );
                    content.min.x = divider + 24.;
                }
                let mut lesson = zone(ui, "lesson", content);
                let mut scroll = egui::ScrollArea::vertical().auto_shrink([false, false]);
                if std::mem::take(&mut self.reset_scroll) {
                    scroll = scroll.vertical_scroll_offset(0.);
                }
                scroll.show(&mut lesson, |ui| {
                    if !ui.memory(|m| m.any_popup_open()) {
                        let dy = content.height() * 0.8;
                        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageDown)) {
                            ui.scroll_with_delta(vec2(0., -dy));
                        } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageUp)) {
                            ui.scroll_with_delta(vec2(0., dy));
                        }
                    }
                    LESSONS[self.page].body(ui, compact, content.height());
                });
                self.footer(ui, footer, &mut page);
                if !ui.memory(|m| m.any_popup_open()) {
                    ui.input_mut(|i| {
                        if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                            page = self.page.saturating_sub(1);
                        } else if i.consume_key(Modifiers::NONE, Key::ArrowRight) && !last {
                            page = self.page + 1;
                        }
                    });
                }
                self.reset_scroll = page != self.page;
                self.page = page;
            });
        if dialog.should_close() {
            self.open = false;
        }
    }

    fn topics(&self, ui: &mut Ui, page: &mut usize) {
        ui.spacing_mut().item_spacing.y = 5.;
        for (i, lesson) in LESSONS.iter().enumerate() {
            if item(ui, lesson.icon, lesson.topic, i == self.page) {
                *page = i;
            }
        }
    }

    fn header(&mut self, ui: &mut Ui, compact: bool, page: &mut usize) {
        let width = ui.available_width();
        ui.horizontal(|ui| {
            let title = if width < 470. {
                "Tutorial"
            } else {
                "Layerwork tutorial"
            };
            ui.label(skin::strong(title, if compact { 24. } else { 32. }));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let close = ui.add(egui::Button::new(skin::icon("x", 26.)).frame(false));
                close.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Close tutorial")
                });
                if close.on_hover_text("Close tutorial · Esc").clicked() {
                    self.open = false;
                }
                let progress = format!("{} of {}", self.page + 1, LESSONS.len());
                if compact {
                    let choose = skin::action(ui, &progress, "chevron-down", 122., 44., false)
                        .on_hover_text("Choose a topic");
                    popup(ui, &choose, 195., |ui| {
                        // A reopened modal can otherwise sit above its old popup.
                        ui.ctx().move_to_top(ui.layer_id());
                        // Keep every topic in reach on the shortest display.
                        ui.spacing_mut().item_spacing.y = 1.;
                        ui.spacing_mut().interact_size.y = 32.;
                        ui.spacing_mut().button_padding.y = 4.;
                        for (i, lesson) in LESSONS.iter().enumerate() {
                            if ui.selectable_label(i == self.page, lesson.topic).clicked() {
                                *page = i;
                            }
                        }
                    });
                } else {
                    ui.label(skin::strong(format!("Step {progress}"), 17.).color(MUTED));
                }
            });
        });
        let (track, _) = ui.allocate_exact_size(vec2(width, 5.), egui::Sense::hover());
        let stride = (track.width() + 5.) / LESSONS.len() as f32;
        for i in 0..LESSONS.len() {
            let segment = Rect::from_min_size(
                track.min + vec2(i as f32 * stride, 0.),
                vec2(stride - 5., 5.),
            );
            ui.painter()
                .rect_filled(segment, 3, if i <= self.page { ACTION } else { LINE });
        }
    }

    fn footer(&mut self, ui: &mut Ui, footer: Rect, page: &mut usize) {
        let last = self.page + 1 == LESSONS.len();
        rule(
            ui,
            footer.left_top() - vec2(0., 12.),
            footer.right_top() - vec2(0., 12.),
        );
        let mut controls = zone(ui, "controls", footer);
        controls.horizontal(|ui| {
            let h = footer.height();
            if self.page == 0 {
                if skin::action(ui, "Close", "", 112., h, false).clicked() {
                    self.open = false;
                }
            } else if skin::action(ui, "Back", "arrow-left", 112., h, false).clicked() {
                *page = self.page - 1;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let advance = if last {
                    skin::action(ui, "Finish", "check", 164., h, true)
                } else {
                    skin::forward(ui, "Next", 164., h)
                };
                if advance.clicked() {
                    if last {
                        self.open = false;
                        *page = 0;
                    } else {
                        *page = self.page + 1;
                    }
                }
            });
        });
    }
}

impl Lesson {
    fn body(&self, ui: &mut Ui, compact: bool, height: f32) {
        let size = if compact { 17. } else { 20. };
        ui.spacing_mut().item_spacing.y = if compact { 9. } else { 16. };
        ui.label(skin::strong(self.title, if compact { 23. } else { 30. }));
        let text_height = if compact && ui.available_width() >= 600. {
            200.
        } else {
            300.
        };
        let h = (height - text_height).clamp(82., 156.);
        illustrations::draw(ui, self.icon, h);
        for line in self.instructions {
            let mut job = egui::text::LayoutJob::default();
            for (i, text) in line.split('*').enumerate() {
                let font = if i % 2 == 0 {
                    regular(size)
                } else {
                    bold(size)
                };
                job.append(text, 0., egui::TextFormat::simple(font, INK));
            }
            ui.add(egui::Label::new(job).wrap());
        }
        ui.label(
            egui::RichText::new(self.tip)
                .size(size - 1.)
                .color(MUTED)
                .italics(),
        );
    }
}

/// Only intercept explicit requests for guidance. Imperative edits and
/// ambiguous questions stay in the normal typed proposal/approval path.
pub(super) fn topic(prompt: &str) -> Option<&'static str> {
    let q = prompt.trim().to_lowercase();
    if ![
        "how do i ",
        "how can i ",
        "how to ",
        "where do i ",
        "where can i ",
        "where is ",
        "show me how ",
        "guide me ",
        "walk me through ",
    ]
    .iter()
    .any(|start| q.starts_with(start))
    {
        return None;
    }
    if ["temperature", "nozzle temp", "bed temp", "filament temp"]
        .iter()
        .any(|word| q.contains(word))
    {
        return Some("Filaments");
    }
    if !q.contains("layerwork") && !q.contains("guide") && !q.contains("tutorial") {
        return None;
    }
    [
        ("export", "Studio & export"),
        ("checkpoint", "History"),
        ("printer setup", "Printer setup"),
        ("plate", "Plates"),
        ("create a part", "Parts"),
        ("new project", "Projects"),
        ("filament", "Filaments"),
    ]
    .into_iter()
    .find_map(|(word, lesson)| q.contains(word).then_some(lesson))
}
impl Tutorial {
    pub(super) fn jump(&mut self, topic: &str) {
        self.page = LESSONS.iter().position(|l| l.topic == topic).unwrap_or(0);
        self.open = true;
        self.reset_scroll = true;
    }
    pub(super) fn explain(topic: &str) -> String {
        if topic == "Filaments" {
            return "In Filaments, choose a color and open Edit color settings. For an inherited nozzle or bed temperature, choose Override. Review changes shows the affected colors before you save. I can point out the controls without changing any values.".to_owned();
        }
        LESSONS
            .iter()
            .find(|l| l.topic == topic)
            .map(|l| l.instructions.join(" ").replace('*', ""))
            .unwrap_or_default()
    }
}
