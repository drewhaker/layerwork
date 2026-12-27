//! Window chrome stays in place while the editor, materials and review scroll.
use super::widgets::{hit, item, popup, rect, rule, text, zone};
use super::*;
use crate::skin::{
    bold, paint_icon, regular, ACTION_HOVER, GREEN, HOVER, MUTED, PAPER, SELECTED, TOP,
};
use egui::{pos2, vec2, Align, Align2, Key, Modifiers, Rect, Response, Stroke, StrokeKind, Ui};

const TABS: [(Panel, &str, Key); 6] = [
    (Panel::Model, "Models", Key::Num1),
    (Panel::Materials, "Filaments", Key::Num2),
    (Panel::Assistant, "AI assistant", Key::Num3),
    (Panel::History, "History", Key::Num4),
    (Panel::Catalog, "Import part", Key::Num5),
    (Panel::Projects, "Projects", Key::Num6),
];

#[derive(Default)]
pub(super) enum ReturnFocus {
    #[default]
    None,
    Launcher,
}

pub(super) fn line(text: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .vertical_align(egui::Align::Center)
        .min_size(egui::vec2(48., 48.))
        .desired_width(width)
}

// Use the native scale on large displays. Scale the whole layout together on
// laptops. A small window can still collapse sidebars and scroll its editors.
pub(super) fn adapt(ctx: &egui::Context) {
    let logical = ctx.screen_rect().size() * ctx.zoom_factor();
    let id = egui::Id::new("design-scale");
    if ctx
        .data(|d| d.get_temp::<egui::Vec2>(id))
        .is_some_and(|previous| (logical - previous).length() < 2.)
    {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, logical));
    let scale = (logical.x / 1586.).min(logical.y / 992.).clamp(0.79, 1.);
    if (ctx.zoom_factor() - scale).abs() > 0.003 {
        ctx.set_zoom_factor(scale);
    }
}

fn header_button(ui: &Ui, bounds: Rect, symbol: &str, label: &str, framed: bool) -> Response {
    let r = hit(ui, symbol, bounds, label);
    let focused = r.hovered() || r.has_focus();
    if framed || focused {
        let line = if focused {
            SELECTED
        } else {
            Color32::from_white_alpha(88)
        };
        ui.painter().rect(
            bounds,
            9,
            if focused {
                Color32::from_white_alpha(27)
            } else {
                Color32::TRANSPARENT
            },
            Stroke::new(1., line),
            StrokeKind::Inside,
        );
    }
    if bounds.width() < 147. {
        paint_icon(ui, bounds.center(), symbol, 27., PAPER);
        return r.on_hover_text(label);
    }
    paint_icon(ui, bounds.left_center() + vec2(30., 0.), symbol, 29., PAPER);
    text(
        ui,
        rect(bounds, 60., 0., bounds.width() - 102., bounds.height()),
        Align::Min,
        label,
        bold(20.),
        PAPER,
    );
    paint_icon(
        ui,
        bounds.right_center() - vec2(24., 0.),
        "chevron-down",
        25.,
        PAPER,
    );
    r.on_hover_text(label)
}

impl App {
    /// Reviews can include unsaved imported bytes and assistant responses.
    /// Keep them available until the user explicitly applies or discards them.
    pub(super) fn pending_preview(&mut self) -> bool {
        if self.preview.is_none() {
            return false;
        }
        self.status = "Apply or discard the preview before leaving this design.".into();
        self.log
            .start("Leave design")
            .blocked("A preview is waiting for review");
        self.error = false;
        true
    }

    pub(super) fn open_studio(&mut self) {
        self.open_export(self.last_export);
    }
    pub(super) fn open_export(&mut self, target: Option<ExportTarget>) {
        if self.preview.is_some() {
            self.log
                .start("Open Studio review")
                .blocked("A preview is waiting for review");
            self.status = "Apply or discard the preview before opening Studio".into();
            self.error = false;
            return;
        }
        if self.panel != Panel::Studio && !self.busy && self.view.is_some() {
            self.export_target = target;
            self.return_panel = self.panel;
            self.panel = Panel::Studio;
            if let Some(past) = &self.model_state.past {
                self.studio_revision = past.rev.clone();
                self.prepare(false);
            } else {
                self.start_review();
            }
        }
    }

    pub(super) fn dismiss_studio(&mut self) {
        self.status.clear();
        self.error = false;
        self.handoff = None;
        self.panel = self.return_panel;
        self.return_focus = ReturnFocus::Launcher;
    }

    pub(super) fn navigate(&mut self, panel: Panel) {
        if !matches!(panel, Panel::Model | Panel::Assistant) && self.pending_preview() {
            return;
        }
        if panel != Panel::Materials {
            self.tutorial.temperature = None;
        }
        if self.panel == Panel::Studio {
            self.handoff = None;
        }
        if !matches!(
            panel,
            Panel::Model | Panel::History | Panel::Assistant | Panel::Studio
        ) {
            if let Some(v) = self
                .view
                .clone()
                .filter(|_| self.model_state.past.is_some())
            {
                self.latest(&v);
            }
        }
        if self.panel != panel {
            self.log.start("Change workspace").succeed(match panel {
                Panel::Projects => "Projects",
                Panel::Create => "Create project",
                Panel::Model => "Models",
                Panel::Materials => "Filaments",
                Panel::History => "History",
                Panel::Assistant => "Assistant",
                Panel::Settings => "Settings",
                Panel::Printers => "Printers",
                Panel::Catalog => "Import part",
                Panel::Studio => "Studio review",
            });
        }
        match panel {
            Panel::Assistant | Panel::Model => self.panes.inspector_hidden = false,
            Panel::History => self.panes.show_history(true),
            _ => {}
        }
        self.panel = panel;
        if panel == Panel::Materials {
            self.refresh_library();
        }
    }

    pub(super) fn keys(&mut self, ctx: &egui::Context) {
        if self.busy
            || self.tutorial.open
            || self.model_state.branch_review.is_some()
            || self.logs.is_some()
            || self.picker.is_some()
            || self.assistant.welcome
            || ctx.memory(|m| m.any_popup_open() || m.top_modal_layer().is_some())
        {
            return;
        }
        ctx.input_mut(|keys| {
            if keys.consume_key(Modifiers::NONE, Key::F1) {
                // The modal only captures focus on the following frame.
                // Don't submit a focused form or chat from this input batch.
                keys.consume_key(Modifiers::NONE, Key::Enter);
                self.tutorial.open = true;
                return;
            }
            if keys.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::L) {
                self.show_debug_logs();
                return;
            }
            let editable = self.view.as_ref().is_some_and(|v| !v.readonly);
            for (panel, _, key) in TABS {
                if keys.consume_key(Modifiers::ALT, key)
                    && (editable || matches!(panel, Panel::Projects | Panel::Materials))
                {
                    self.navigate(panel);
                }
            }
            if editable && keys.consume_key(Modifiers::ALT, Key::S) {
                self.open_studio();
            }
            if keys.consume_key(Modifiers::NONE, Key::Escape) {
                match self.panel {
                    Panel::Studio => self.dismiss_studio(),
                    Panel::Model if self.preview.is_none() => self.color_edit = None,
                    Panel::Projects
                    | Panel::Settings
                    | Panel::Printers
                    | Panel::Create
                    | Panel::Catalog
                    | Panel::History => self.navigate(Panel::Model),
                    _ => {}
                }
            }
        });
    }

    fn project_menu(&mut self, ui: &mut Ui) {
        if self.preview.is_some() {
            ui.label("Apply or discard the preview before switching projects.");
            return;
        }
        if item(ui, "circle-plus", "Create new project", false) {
            self.navigate(Panel::Create);
        }
        if item(ui, "folders", "Open & manage projects", false) {
            self.navigate(Panel::Projects);
        }
        if self.view.as_ref().is_some_and(|v| v.recovered)
            && item(ui, "check", "Resume recovered copy", true)
        {
            self.navigate(Panel::Model);
        }
        let mut chosen = None;
        for (i, row) in self
            .projects
            .recent
            .iter()
            .filter(|p| !p.archived)
            .take(8)
            .enumerate()
        {
            if i == 0 {
                ui.separator();
                ui.weak("Recent projects");
            }
            let active = self
                .view
                .as_ref()
                .is_some_and(|v| v.root == row.root && v.project_id == row.id);
            if item(
                ui,
                if active { "check" } else { "folder" },
                &row.name,
                active,
            ) {
                chosen = Some((row.clone(), active));
            }
        }
        if let Some((row, active)) = chosen {
            if active {
                self.navigate(Panel::Model);
            } else if self.view.is_some() {
                self.open_window(&row.id);
            } else {
                self.open_listed(row, false);
            }
        }
        if self.view.is_some() {
            ui.separator();
            if item(ui, "folder-closed", "Close project", false) {
                self.submit(
                    "Close project",
                    Box::new(|b| {
                        *b = None;
                        projects::landing("Project closed")
                    }),
                );
            }
        }
    }

    pub(super) fn choose_branch(&mut self, v: &View, name: &str) {
        if name == v.branch || self.pending_preview() {
            return;
        }
        if v.dirty {
            self.projects.switch = Some(name.to_owned());
        } else {
            self.switch_to(name.to_owned(), None);
        }
    }

    fn branch_menu(&mut self, ui: &mut Ui, v: &View) {
        for branch in &v.branches {
            let active = *branch == v.branch;
            if item(
                ui,
                if active { "check" } else { "git-branch" },
                branch,
                active,
            ) {
                self.choose_branch(v, branch);
            }
        }
        ui.separator();
        if item(ui, "history", "Project history", false) {
            if self.panel == Panel::Assistant && ui.ctx().screen_rect().width() >= 1191. {
                self.panes.show_history(true);
                self.model_state.expanded = true;
            } else {
                self.navigate(Panel::History);
            }
        }
    }

    fn header(&mut self, ui: &mut Ui, bounds: Rect) {
        let w = bounds.width();
        let small = w < 820.;
        let top = (bounds.height() - 44.) / 2.;
        ui.painter().rect_filled(bounds, 0., TOP);
        let view = self.view.clone();
        let writable = view.as_ref().is_some_and(|v| !v.readonly);
        let editor =
            writable && matches!(self.panel, Panel::Model | Panel::Assistant | Panel::History);
        let mut x = if w < 700. {
            let menu = header_button(
                ui,
                rect(bounds, 4., top, 46., 44.),
                "menu",
                "Navigation",
                false,
            );
            popup(ui, &menu, 244., |ui| {
                for (panel, label, _) in TABS {
                    if (writable || matches!(panel, Panel::Projects | Panel::Materials))
                        && item(ui, nav_icon(panel), label, self.panel == panel)
                    {
                        self.navigate(panel);
                    }
                }
                if editor {
                    let label = if self.panes.inspector_hidden {
                        "Show Part / Assistant"
                    } else {
                        "Hide Part / Assistant"
                    };
                    if item(ui, "panel-right", label, false) {
                        self.panes.inspector_hidden = !self.panes.inspector_hidden;
                    }
                }
                if item(ui, "printer", "Printers", false) {
                    self.navigate(Panel::Printers);
                }
                if item(ui, "circle-plus", "Create new", false) {
                    self.navigate(Panel::Create);
                }
                if item(ui, "circle-help", "Help", false) {
                    self.tutorial.open = true;
                }
                if item(ui, "settings", "Settings", false) {
                    self.navigate(Panel::Settings);
                }
                if self.log.is_enabled() && item(ui, "scroll-text", "Debug logs on", false) {
                    self.show_debug_logs();
                }
            });
            51.
        } else {
            0.
        };
        if w >= 980. {
            let label = if self.rail_collapsed {
                "Expand navigation"
            } else {
                "Collapse navigation"
            };
            if header_button(ui, rect(bounds, 9., top, 44., 44.), "menu", label, false).clicked() {
                self.rail_collapsed = !self.rail_collapsed;
            }
            x += 48.;
        }
        if !small || w > 555. {
            let logo = rect(
                bounds,
                x + if small { 10. } else { 26. },
                top + 1.,
                42.,
                42.,
            );
            egui::Image::new(&self.logo).paint_at(ui, logo.expand(3.));
            if w >= 1280. || view.is_none() && w > 780. {
                text(
                    ui,
                    rect(bounds, x + 81., top, 180., 44.),
                    Align::Min,
                    "Layerwork",
                    bold(34.),
                    Color32::WHITE,
                );
                let separator = bounds.left() + x + 268.;
                ui.painter().vline(
                    separator,
                    bounds.top() + top + 1. ..=bounds.bottom() - top - 1.,
                    Stroke::new(1.45, Color32::from_white_alpha(112)),
                );
                x += 293.;
            } else {
                x += if small { 58. } else { 82. };
            }
        }
        if editor && w >= 700. {
            let expanded = self.panel == Panel::History
                || self.model_state.expanded
                || self.model_state.past.is_some();
            let wide =
                workspace::Panes::can_show_history(self.body_rect(ui.max_rect(), bounds.height()));
            let history = wide
                && self
                    .panes
                    .history_visible(self.panel == Panel::Assistant, expanded);
            let (icon, label) = if history {
                ("panel-left-close", "Hide history")
            } else {
                ("panel-left-open", "Show history")
            };
            if header_button(ui, rect(bounds, x, top, 44., 44.), icon, label, false).clicked() {
                if wide {
                    self.panes.show_history(!history);
                } else {
                    self.open_editor(workspace::Dialog::History);
                }
            }
            x += 46.;
            let (icon, label) = if self.panes.inspector_hidden {
                ("panel-right-open", "Show Part / Assistant")
            } else {
                ("panel-right-close", "Hide Part / Assistant")
            };
            if header_button(ui, rect(bounds, x, top, 44., 44.), icon, label, false).clicked() {
                self.panes.inspector_hidden = !self.panes.inspector_hidden;
            }
            x += 48.;
        }
        let studio_width = if small { 90. } else { 222. };
        let printer_width = if w < 975. { 47. } else { 295. };
        let end = w - if small { 8. } else { 13. };
        let printer_left = end - studio_width - printer_width - if small { 10. } else { 20. };
        let available = printer_left - x - 8.;
        let has_branch = view.is_some();
        let project_width = if has_branch {
            (available * 0.52).clamp(46., 295.)
        } else {
            available.clamp(46., 310.)
        };
        let title = view.as_ref().map(|v| self.projects.header_name(v));
        let title = title.as_deref().unwrap_or("Open project");
        let measured = ui.fonts(|f| f.layout_no_wrap(title.into(), bold(20.), PAPER).size().x);
        let project_width = project_width.min((measured + 105.).max(201.));
        let project = header_button(
            ui,
            rect(bounds, x, top, project_width, 44.),
            "folder",
            title,
            false,
        );
        popup(ui, &project, 302., |ui| self.project_menu(ui));
        x += project_width + if small { 4. } else { 8. };
        if let Some(v) = &view {
            let width = (printer_left - x - 4.).clamp(41., 240.);
            let measured = ui.fonts(|f| {
                f.layout_no_wrap(v.branch.clone(), bold(20.), PAPER)
                    .size()
                    .x
            });
            let width = width.min(measured + 105.);
            let branch = header_button(
                ui,
                rect(bounds, x, top, width, 44.),
                "git-branch",
                &v.branch,
                false,
            );
            if v.dirty {
                ui.painter().circle_filled(
                    branch.rect.left_top() + vec2(40., 10.),
                    4.,
                    crate::skin::AMBER,
                );
            }
            if writable {
                popup(ui, &branch, 270., |ui| self.branch_menu(ui, v));
            }
        }
        let studio = self.panel == Panel::Studio;
        let printer = if studio {
            self.handoff.as_ref().map(Handoff::printer)
        } else {
            self.model_state
                .past
                .as_ref()
                .map(|p| p.design.scene.printer)
                .or_else(|| view.as_ref().map(|v| v.design.scene.printer))
        };
        let hardware = if studio {
            self.handoff.as_ref().map(Handoff::hardware)
        } else {
            self.model_state
                .past
                .as_ref()
                .map(|p| p.design.hardware)
                .or_else(|| view.as_ref().map(|v| v.design.hardware))
        }
        .unwrap_or(self.defaults.hardware);
        let printer_label = |p| {
            format!(
                "{}  ·  {} mm",
                printer_name(&p),
                hardware.get(p).nozzle.mm()
            )
        };
        let label = if !studio {
            self.model_state
                .past
                .as_ref()
                .map(|p| &p.design)
                .or_else(|| view.as_ref().map(|v| &v.design))
                .and_then(|d| d.instances.get(&d.scene.printer))
                .map(|m| format!("{} · {} mm", m.name, m.hardware.nozzle.mm()))
        } else {
            None
        }
        .unwrap_or_else(|| printer_label(printer.unwrap_or(self.defaults.printer)));
        let r = header_button(
            ui,
            rect(bounds, printer_left, top, printer_width, 44.),
            "printer",
            &label,
            true,
        );
        if let Some(current) = printer.filter(|_| {
            writable && (studio || self.preview.is_none() && self.model_state.past.is_none())
        }) {
            if let Some(p) = widgets::printer_popup(ui, &r, 345., current, printer_label) {
                if studio {
                    if let Some(h) = &mut self.handoff {
                        h.set_printer(p);
                    }
                } else {
                    self.act("Change printer", move |b| {
                        let mut d = b.design.clone();
                        d.scene.printer = p;
                        b.draft(d)?;
                        Ok(note("Printer updated in draft"))
                    });
                }
            }
        } else if view.is_none() && r.clicked() {
            self.navigate(Panel::Settings);
        }
        let bounds = rect(bounds, end - studio_width, top, studio_width, 44.);
        let current = printer.unwrap_or(self.defaults.printer);
        let label = if studio {
            "Close review"
        } else {
            self.last_export
                .unwrap_or_else(|| ExportTarget::Slicer(Slicer::for_printer(current)))
                .label()
        };
        let bounds = if studio {
            bounds
        } else {
            let split = bounds.right() - 42.;
            let menu = hit(
                ui,
                "export choices",
                bounds.with_min_x(split),
                "Export targets",
            )
            .on_hover_text("Export targets");
            ui.painter().rect_filled(
                menu.rect,
                8,
                if menu.hovered() || menu.has_focus() {
                    ACTION_HOVER
                } else {
                    ACTION
                },
            );
            paint_icon(ui, menu.rect.center(), "chevron-down", 21., PAPER);
            popup(ui, &menu, 395., |ui| {
                if self.export_menu(ui, current, writable) {
                    self.settings_section = settings::Section::Export;
                    self.navigate(Panel::Settings);
                }
            });
            bounds.with_max_x(split - 2.)
        };
        let r = hit(ui, "launch", bounds, label);
        let fill = if !writable && !studio {
            Color32::from_white_alpha(38)
        } else if r.hovered() || r.has_focus() {
            ACTION_HOVER
        } else {
            ACTION
        };
        ui.painter().rect_filled(bounds, 9, fill);
        if r.has_focus() {
            ui.painter()
                .rect_stroke(bounds, 9, Stroke::new(2., PAPER), StrokeKind::Inside);
        }
        let ink = if writable || studio {
            Color32::WHITE
        } else {
            Color32::from_white_alpha(195)
        };
        if !small {
            text(
                ui,
                bounds.shrink2(vec2(4., 0.)),
                Align::Center,
                label,
                bold(19.),
                ink,
            );
        }
        if small {
            paint_icon(
                ui,
                bounds.center(),
                if studio { "x" } else { "arrow-up-right" },
                25.,
                ink,
            );
        }
        if matches!(self.return_focus, ReturnFocus::Launcher) {
            r.request_focus();
            self.return_focus = ReturnFocus::None;
        }
        if r.clicked() && studio {
            self.dismiss_studio();
        } else if r.clicked() && writable {
            self.open_studio();
        }
        r.on_hover_text(if studio {
            "Close review · Escape"
        } else if writable {
            "Review plates and materials · Alt+S"
        } else {
            "Open an editable project first"
        });
    }

    fn rail(&mut self, ui: &mut Ui, bounds: Rect) {
        let roomy = bounds.width() >= 140.;
        let studio = self.panel == Panel::Studio;
        let compact = bounds.height() < if studio { 885. } else { 670. };
        let horizontal = roomy && (self.panel == Panel::Assistant || compact);
        let margin = if horizontal {
            7.
        } else if roomy {
            10.
        } else {
            13.
        };
        let first = if self.view.is_some() {
            (Panel::Model, "Models")
        } else {
            (Panel::Projects, "Projects")
        };
        let mut rows = vec![
            first,
            (Panel::Materials, "Filaments"),
            (Panel::Printers, "Printers"),
            (Panel::Create, "Create new"),
        ];
        if studio {
            rows.extend([(Panel::History, "History"), (Panel::Catalog, "Import")]);
        }
        // Keep Help and Settings together at the bottom. Allow for all eight
        // Studio buttons even in a window at the minimum height.
        let (padding, step, h) = if horizontal || compact {
            let stride = ((bounds.height() - 30.) / (rows.len() + 2) as f32).min(56.);
            (15., stride, (stride - 5.).min(48.))
        } else if roomy {
            (25., 108., 96.)
        } else {
            (20., 104., 81.)
        };
        let settings = bounds.bottom() - padding - h;
        let upper = rows
            .into_iter()
            .enumerate()
            .map(|(i, (p, label))| (Some(p), label, bounds.top() + padding + step * i as f32));
        for (panel, label, y) in upper.chain([
            (None, "Help", settings - step),
            (Some(Panel::Settings), "Settings", settings),
        ]) {
            let icon = panel.map_or("circle-help", nav_icon);
            let tile = Rect::from_min_size(
                pos2(bounds.left() + margin, y),
                vec2(bounds.width() - 2. * margin, h),
            );
            let selected = panel.is_some_and(|p| match self.panel {
                Panel::Model if self.view.is_none() => p == Panel::Create,
                Panel::Assistant | Panel::Catalog => p == Panel::Model,
                active => p == active,
            });
            let r = hit(ui, label, tile, label);
            if selected || r.hovered() || r.has_focus() {
                ui.painter()
                    .rect_filled(tile, 9, if selected { SELECTED } else { HOVER });
            }
            if r.has_focus() {
                ui.painter()
                    .rect_stroke(tile, 9, Stroke::new(1., ACTION), StrokeKind::Inside);
            }
            let icon_only = bounds.width() < 105. || compact && !horizontal;
            if icon_only {
                paint_icon(ui, tile.center(), icon, 29., INK);
            } else if horizontal {
                paint_icon(
                    ui,
                    tile.left_center() + vec2(21., 0.),
                    icon,
                    27.,
                    if selected { INK } else { MUTED },
                );
                text(
                    ui,
                    rect(tile, 42., 0., tile.width() - 46., h),
                    Align::Min,
                    label,
                    if selected { bold(18.) } else { regular(17.5) },
                    INK,
                );
            } else {
                paint_icon(
                    ui,
                    tile.center_top() + vec2(0., if roomy { 32. } else { 26. }),
                    icon,
                    if roomy { 35. } else { 33. },
                    INK,
                );
                text(
                    ui,
                    rect(tile, -4., h - 36., tile.width() + 8., 29.),
                    Align::Center,
                    label,
                    if selected { bold(18.5) } else { regular(18.5) },
                    INK,
                );
            }
            if r.clicked() {
                if let Some(p) = panel {
                    self.navigate(p);
                } else {
                    self.tutorial.open = true;
                }
            }
            if panel.is_none() {
                r.on_hover_text("Help · Layerwork tutorial · F1");
            } else if panel == Some(Panel::Settings) && self.log.is_enabled() {
                ui.painter()
                    .circle_filled(tile.right_top() + vec2(-9., 9.), 5., GREEN);
                r.on_hover_text("Settings · Debug logs are recording actions and chat");
            } else if icon_only {
                r.on_hover_text(label);
            }
        }
        rule(ui, bounds.right_top(), bounds.right_bottom());
    }

    fn body_rect(&self, bounds: Rect, top: f32) -> Rect {
        let width = match (bounds.width(), self.panel) {
            (w, _) if w < 700. => 0.,
            (w, _) if w < 980. || self.rail_collapsed => 74.,
            (_, Panel::Assistant) if self.model_state.expanded => 120.,
            (_, Panel::Assistant | Panel::Create | Panel::Settings | Panel::Projects) => 150.,
            (_, Panel::Materials | Panel::Studio) => 126.,
            _ if self.view.is_none() => 150.,
            _ => 118.,
        };
        Rect::from_min_max(bounds.min + vec2(width + 1., top), bounds.max)
    }

    pub(super) fn workspace(&mut self, ui: &mut Ui) {
        let bounds = ui.max_rect();
        let top = if bounds.width() < 700. { 58. } else { 67. };
        self.header(ui, rect(bounds, 0., 0., bounds.width(), top));
        let body = self.body_rect(bounds, top);
        let width = body.left() - bounds.left() - 1.;
        if width > 0. {
            self.rail(ui, rect(bounds, 0., top, width, bounds.height() - top));
        }
        let v = self.view.clone();
        let mut page = zone(ui, ("page", self.panel), body);
        if self.panel == Panel::Printers {
            self.printers_ui(&mut page);
            return;
        }
        if self.panel == Panel::Settings {
            self.settings_ui(&mut page);
            return;
        }
        if self.panel == Panel::Materials {
            self.filament_workspace(&mut page);
            return;
        }
        if self.panel == Panel::Create
            || v.is_none() && !matches!(self.panel, Panel::Projects | Panel::Settings)
        {
            self.new_project(&mut page);
            return;
        }
        if let Some(v) = &v {
            if !v.readonly
                && matches!(
                    self.panel,
                    Panel::Model | Panel::Assistant | Panel::History | Panel::Catalog
                )
            {
                self.model_workspace(&mut page, v);
                if self.panel == Panel::Catalog {
                    self.catalog_ui(ui.ctx(), v);
                }
                return;
            }
            if !v.readonly && self.panel == Panel::Studio {
                self.studio(&mut page, v);
                return;
            }
        }
        let mut page = zone(&mut page, "contents", body.shrink(20.));
        // Leave the rightmost controls (refresh, archive and rename) clear
        // of the scrollbar while a long project list is in use.
        if self.panel == Panel::Projects {
            let scroll = &mut page.spacing_mut().scroll;
            scroll.floating_allocated_width = scroll.bar_width + 6.;
        }
        let id = (
            v.as_ref().map(|v| &v.project_id),
            self.panel,
            self.preview.is_some(),
            self.assistant.reviewing(),
        );
        egui::ScrollArea::vertical().id_salt(id).show(&mut page,|ui| {
            if self.panel==Panel::Projects {
                self.project_library(ui, v.as_deref());
                return;
            }
            let v=v.as_ref().unwrap();
            if v.readonly {
                ui.colored_label(Color32::DARK_RED,"This preview can omit newer features. Open with a newer Layerwork before making changes or exporting.");
                self.camera.draw(ui, &v.objects, &mut self.selected, v.design.scene.printer, 270.);
                for (n, scene) in v.design.plates().enumerate() {
                    ui.strong(format!("Plate {} · {}", n+1,printer_name(&scene.printer)));
                    for p in &scene.parts { ui.label(&p.name); }
                }
            }
        });
    }

    pub(super) fn overlays(&mut self, ctx: &egui::Context) {
        if self.logs.is_some() || self.tutorial.open {
            return;
        }
        if self.projects.switch.is_some() {
            let m = egui::Modal::new(egui::Id::new("switch")).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 60.).min(440.));
                ui.heading("Switch branch");
                ui.add_enabled_ui(!self.busy, |ui| self.switch_ui(ui));
            });
            if !self.busy && m.should_close() {
                self.projects.switch = None;
            }
        }
        if !self.busy && self.status.is_empty() {
            self.last_status.clear();
            return;
        }
        let now = ctx.input(|i| i.time);
        if self.busy || self.last_status != self.status {
            self.last_status.clone_from(&self.status);
            self.hide_at = now + 5.5;
        }
        if !self.busy && !self.error {
            if now >= self.hide_at {
                self.status.clear();
                return;
            }
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(self.hide_at - now));
            // Success notices from the previous page must not intercept the
            // wizard footer. Errors and cancellable work remain accessible.
            if ctx.memory(|m| m.top_modal_layer().is_some()) {
                return;
            }
        }
        let max = (ctx.screen_rect().width() - 60.).clamp(200., 630.);
        // A bottom-centered notice can intercept typing or sending when
        // the composer spans the whole window.
        let (corner, offset) =
            if self.panel == Panel::Assistant && ctx.screen_rect().width() < 1050. {
                (Align2::CENTER_TOP, vec2(0., 116.))
            } else {
                (Align2::CENTER_BOTTOM, vec2(0., -23.))
            };
        let notice = egui::Area::new(egui::Id::new("notification"))
            .order(egui::Order::Foreground)
            .movable(false)
            .anchor(corner, offset)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::symmetric(14, 7))
                    .show(ui, |ui| {
                        ui.set_max_width(max);
                        if self.busy {
                            self.busy_message(ui);
                        } else {
                            self.notification(ui, max);
                        }
                    });
            });
        // A failed import or request must stay actionable over its dialog.
        ctx.move_to_top(notice.response.layer_id);
    }

    fn busy_message(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.spinner();
            if let Some(gate) = &self.export_gate {
                if gate.preparing() {
                    ui.label("Checking the 3MF…");
                    if ui.button("Cancel export").clicked() {
                        gate.cancel();
                    }
                } else {
                    ui.label(if gate.cancelled() {
                        "Canceling export…"
                    } else {
                        "Saving 3MF…"
                    });
                }
            } else {
                ui.label("Working…");
            }
            if let Some(flag) = &self.cancel {
                if ui.button("Cancel").clicked() {
                    flag.store(true, std::sync::atomic::Ordering::Release);
                }
            }
        });
    }

    fn notification(&mut self, ui: &mut Ui, max: f32) {
        let (symbol, color) = if self.error {
            ("circle-alert", ui.visuals().error_fg_color)
        } else if self.preview.is_some() {
            ("info", ACTION)
        } else {
            ("circle-check", GREEN)
        };
        let label = ui
            .painter()
            .layout(self.status.clone(), regular(18.), INK, max - 85.);
        let w = (label.size().x + 85.).min(max);
        let h = (label.size().y + 4.).clamp(41., 125.);
        let (bounds, _) = ui.allocate_exact_size(vec2(w, h), egui::Sense::hover());
        paint_icon(ui, bounds.left_center() + vec2(13., 0.), symbol, 25., color);
        let content = rect(bounds, 37., 0., w - 80., h);
        let mut message = zone(ui, "message", content);
        if label.size().y <= h {
            message.centered_and_justified(|ui| ui.add(egui::Label::new(label).selectable(true)));
        } else {
            egui::ScrollArea::vertical()
                .id_salt(&self.status)
                .show(&mut message, |ui| {
                    ui.add(egui::Label::new(label).selectable(true));
                });
        }
        let close = hit(
            ui,
            "dismiss",
            rect(bounds, w - 40., (h - 40.) / 2., 40., 40.),
            "Dismiss",
        );
        paint_icon(
            ui,
            close.rect.center(),
            "x",
            22.,
            if close.hovered() || close.has_focus() {
                ACTION
            } else {
                MUTED
            },
        );
        if close.on_hover_text("Dismiss").clicked() {
            self.status.clear();
            self.error = false;
        }
    }
}

fn nav_icon(p: Panel) -> &'static str {
    match p {
        Panel::Model => "box",
        Panel::Materials => "spool",
        Panel::History => "history",
        Panel::Catalog => "download",
        Panel::Assistant => "sparkles",
        Panel::Projects => "folders",
        Panel::Printers => "printer",
        Panel::Settings => "settings",
        Panel::Studio => "printer",
        Panel::Create => "circle-plus",
    }
}
