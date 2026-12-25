//! Keep the project header and global actions reachable while scrolling long
//! editors. Each workspace and review has its own scroll position and focus.
use super::*;
use egui::{Key, Modifiers};

const TABS: [(Panel, &str, Key); 6] = [
    (Panel::Model, "Models", Key::Num1),
    (Panel::Materials, "Filaments", Key::Num2),
    (Panel::Assistant, "AI assistant", Key::Num3),
    (Panel::History, "History", Key::Num4),
    (Panel::Catalog, "Import & search", Key::Num5),
    (Panel::Projects, "Projects", Key::Num6),
];

#[derive(Default)]
pub(super) enum ReturnFocus {
    #[default]
    None,
    Launcher,
    Review,
}

pub(super) fn line(text: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .vertical_align(egui::Align::Center)
        .min_size(egui::vec2(48., 48.))
        .desired_width(width)
}

impl App {
    pub(super) fn open_studio(&mut self) {
        if self.panel != Panel::Studio {
            self.return_panel = self.panel;
            self.panel = Panel::Studio;
        }
    }

    pub(super) fn dismiss_studio(&mut self) {
        self.status.clear();
        self.error = false;
        if self.handoff.take().is_some() {
            self.return_focus = ReturnFocus::Review;
        } else {
            self.panel = self.return_panel;
            self.return_focus = ReturnFocus::Launcher;
        }
    }

    pub(super) fn keys(&mut self, ctx: &egui::Context) {
        if self.view.as_ref().is_none_or(|v| v.readonly)
            || self.busy
            || self.picker.is_some()
            || self.assistant.welcome
            || ctx.memory(|m| m.any_popup_open())
        {
            return;
        }
        ctx.input_mut(|keys| {
            for (panel, _, key) in TABS {
                if keys.consume_key(Modifiers::ALT, key) {
                    self.panel = panel;
                }
            }
            if keys.consume_key(Modifiers::ALT, Key::S) {
                self.open_studio();
            }
            if self.panel == Panel::Studio && keys.consume_key(Modifiers::NONE, Key::Escape) {
                self.dismiss_studio();
            }
            if self.panel == Panel::Model
                && self.color_edit.is_some()
                && self.preview.is_none()
                && keys.consume_key(Modifiers::NONE, Key::Escape)
            {
                self.color_edit = None;
            }
        });
    }

    pub(super) fn launcher(&mut self, ui: &mut egui::Ui) {
        if self.view.is_none() {
            return;
        }
        let button = ui
            .add_enabled(
                !self.busy && self.view.as_ref().is_some_and(|v| !v.readonly),
                egui::Button::new(RichText::new("Open in Studio").color(Color32::WHITE)).fill(TEAL),
            )
            .on_hover_text("Review a checkpoint or draft · Alt+S");
        if matches!(self.return_focus, ReturnFocus::Launcher) {
            button.request_focus();
            self.return_focus = ReturnFocus::None;
        }
        if button.clicked() {
            self.open_studio();
        }
    }

    fn tabs(&mut self, ui: &mut egui::Ui, v: &View) {
        let compact = ui.available_width() < 420.
            || (ui.available_height() < 450. && ui.available_width() < 620.);
        ui.horizontal_wrapped(|ui| {
            let title = if compact { 19. } else { 26. };
            let width = (ui.available_width() * 0.55).max(90.);
            ui.add_sized(
                [
                    width.min(ui.fonts(|f| {
                        f.layout_no_wrap(v.name.clone(), egui::FontId::proportional(title), INK)
                            .size()
                            .x
                            + 2.
                    })),
                    40.,
                ],
                egui::Label::new(RichText::new(&v.name).size(title)).truncate(),
            )
            .on_hover_text(&v.name);
            ui.add(
                egui::Label::new(format!(
                    "{}   /   {}   {}",
                    v.branch,
                    &v.head[..8],
                    if v.dirty { "·  Draft" } else { "" }
                ))
                .truncate(),
            )
            .on_hover_text(format!("{} · {}", v.branch, v.head));
        });
        ui.horizontal_wrapped(|ui| {
            let selected = TABS
                .iter()
                .find(|(p, _, _)| *p == self.panel)
                .map_or("Workspaces", |(_, l, _)| *l);
            let mut draw = |ui: &mut egui::Ui| {
                for (index, (p, label, _)) in TABS.into_iter().enumerate() {
                    let choice = ui
                        .selectable_value(&mut self.panel, p, label)
                        .on_hover_text(format!("Alt+{}", index + 1));
                    if compact && choice.clicked() {
                        ui.close_menu();
                    }
                }
            };
            if v.readonly {
                ui.strong("Read-only");
            } else if compact {
                egui::ComboBox::from_id_salt("workspace")
                    .selected_text(selected)
                    .show_ui(ui, draw);
            } else {
                draw(ui);
            }
            if ui.button("Close project").clicked() {
                self.submit(Box::new(|b| {
                    *b = None;
                    projects::recent("Project closed")
                }));
            }
        });
        ui.separator();
    }

    pub(super) fn workspace(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.view.clone() else {
            egui::ScrollArea::vertical()
                .id_salt("welcome")
                .show(ui, |ui| self.welcome(ui));
            return;
        };
        self.tabs(ui, &v);
        let review = match self.panel {
            Panel::Studio => self.handoff.is_some(),
            Panel::Assistant => self.assistant.reviewing(),
            Panel::Model => self.preview.is_some(),
            _ => false,
        };
        egui::ScrollArea::vertical()
            .id_salt((&v.project_id,self.panel,review))
            .show(ui, |ui| {
                if v.readonly {
                    ui.colored_label(Color32::DARK_RED,"This preview can omit newer features. Open with a newer Layerwork before making changes or exporting.");
                    self.camera.draw(ui, &v.objects, &mut self.selected, v.design.scene.printer.limit_mm(), 270.);
                    for (n, scene) in v.design.plates().enumerate() {
                        ui.strong(format!("Plate {} · {}", n+1,printer_name(&scene.printer)));
                        for p in &scene.parts { ui.label(&p.name); }
                    }
                    return;
                }
                match self.panel {
                    Panel::Assistant=>self.assistant_ui(ui, &v),
                    Panel::Projects=>self.manage_projects(ui,&v),
                    Panel::Model => self.model_workspace(ui, &v),
                    Panel::Catalog => self.catalog_ui(ui),
                    Panel::History => self.history(ui, &v),
                    Panel::Materials => self.materials(ui, &v),
                    Panel::Studio => self.studio(ui, &v),
                }
            });
    }
}
