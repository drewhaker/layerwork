//! Fixed export bar. The plate list and assignment pane scroll independently
//! on a desktop and become a single scroll area on narrow displays.
use super::*;

pub(super) const ACCENT: Color32 = Color32::from_rgb(0, 111, 93);
pub(super) const WASH: Color32 = Color32::from_rgb(233, 250, 243);
pub(super) const FITS: Color32 = Color32::from_rgb(0, 118, 55);

pub(super) fn row(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_space(vec2(ui.available_width(), height)).1
}

pub(super) fn pane(ui: &mut Ui, name: &str, rect: Rect) -> Ui {
    let mut child = widgets::zone(ui, name, rect);
    child.spacing_mut().item_spacing.y = 0.;
    child
}

/// One line of text, ellipsized before the trailing control. Return the
/// painted width to keep adjacent arrows close to short names.
pub(super) fn caption(ui: &Ui, rect: Rect, text: &str, font: FontId, color: Color32) -> f32 {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width().max(1.));
    let galley = ui.painter().layout_job(job);
    let size = galley.size();
    ui.painter()
        .galley(rect.left_center() - vec2(0., size.y / 2.), galley, color);
    size.x
}

pub(super) fn hit(ui: &Ui, rect: Rect, id: impl std::hash::Hash, label: &str) -> Response {
    let response = widgets::hit(ui, id, rect, label);
    if response.gained_focus() {
        response.scroll_to_me(None);
    }
    response
}

pub(super) fn outline(ui: &Ui, response: &Response, fill: Color32, normal: Color32) {
    let active = response.hovered() || response.has_focus();
    let stroke = if active {
        Stroke::new(1.8, ACCENT)
    } else {
        Stroke::new(1.3, normal)
    };
    ui.painter().rect(
        response.rect,
        10,
        if response.is_pointer_button_down_on() {
            skin::SELECTED
        } else {
            fill
        },
        stroke,
        StrokeKind::Inside,
    );
}

pub(super) fn menu(ui: &Ui, response: &Response, menu: impl FnOnce(&mut Ui)) {
    widgets::popup(ui, response, response.rect.width().max(215.), |ui| {
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
        menu(ui);
    });
}

impl Handoff {
    pub(super) fn review(
        &mut self,
        ui: &mut Ui,
        v: &View,
        exe: &str,
        log: &diagnostics::Log,
    ) -> Option<bool> {
        let bounds = ui.available_rect_before_wrap();
        let w = bounds.width();
        let h = bounds.height();
        let wide = w >= 886. && h >= 465.;
        let scale = if wide {
            (w / 1466.).min(h / 924.).clamp(0.75, 1.)
        } else {
            (w / 700.).clamp(0.72, 0.9)
        };
        let margin = (w * 0.0205).clamp(12., 30.);
        let foot = bounds.bottom() - if w < 610. { 98. } else { 95. * scale };
        ui.painter().rect_filled(bounds, 0, Color32::WHITE);
        let mut canvas = pane(ui, "studio-review", bounds);
        let footer = Rect::from_min_max(pos2(bounds.left(), foot), bounds.max);
        let body = Rect::from_min_max(
            bounds.min + vec2(margin, 0.),
            pos2(bounds.right() - margin, foot - 14. * scale),
        );
        let check = if wide {
            let top = body.top() + 148. * scale;
            self.title(&canvas, body.with_max_y(top), v, scale);
            let split = bounds.left() + w * 0.551;
            let content = body.with_min_y(top).with_max_y(foot - 20. * scale);
            canvas
                .painter()
                .vline(split, content.y_range(), Stroke::new(1.1, LINE));
            let mut left = pane(
                &mut canvas,
                "plates",
                content.with_max_x(split - 22. * scale),
            );
            let mut right = pane(
                &mut canvas,
                "materials",
                content.with_min_x(split + 32. * scale),
            );
            egui::ScrollArea::vertical()
                .id_salt("plate-list")
                .show(&mut left, |ui| {
                    self.plate_list(ui, scale, content.height());
                });
            egui::ScrollArea::vertical()
                .id_salt("assignment-list")
                .show(&mut right, |ui| self.assignments(ui, v, exe, scale))
                .inner
        } else {
            let mut child = pane(&mut canvas, "scroll", body);
            egui::ScrollArea::vertical()
                .id_salt("review-list")
                .show(&mut child, |ui| {
                    let title = row(ui, if w < 510. { 108. } else { 129. });
                    self.title(ui, title, v, scale);
                    self.plate_list(ui, scale, (body.height() - title.height()).min(550.));
                    ui.add_space(18.);
                    ui.painter()
                        .hline(body.x_range(), ui.cursor().top(), Stroke::new(1., LINE));
                    ui.add_space(10.);
                    self.assignments(ui, v, exe, scale)
                })
                .inner
        };
        if let Some(action) = self.check_action.take() {
            let trace = log.start(action);
            match &check {
                Ok(()) => trace.succeed("Ready to export"),
                Err(error) => trace.failed(error),
            }
        }
        self.footer(&mut canvas, footer, scale, check.is_ok(), exe)
    }

    fn title(&mut self, ui: &Ui, rect: Rect, v: &View, scale: f32) {
        let small = rect.width() < 500.;
        let title_size = (rect.width() / 12.2).min(49. * scale).max(18.);
        let title_y = rect.top() + if small { 30. } else { 60. * scale };
        let heading = Rect::from_center_size(
            pos2(rect.center().x, title_y),
            vec2(rect.width(), title_size * 1.3),
        );
        caption(
            ui,
            heading,
            "Review for Bambu Studio",
            bold(title_size),
            INK,
        );

        let y = if small {
            rect.bottom() - 35.
        } else {
            rect.top() + 106. * scale
        };
        let tools_y = if small || rect.width() < 750. {
            y
        } else {
            title_y
        };
        let tools = [
            (Dialog::History, "history", "Export history"),
            (Dialog::Executable, "settings-2", "Studio settings"),
        ];
        for (i, (dialog, icon, label)) in tools.into_iter().enumerate() {
            let icon_rect = Rect::from_center_size(
                pos2(rect.right() - 22. - (1 - i) as f32 * 48., tools_y),
                vec2(44., 44.),
            );
            let r = hit(ui, icon_rect, icon, label).on_hover_text(label);
            outline(ui, &r, Color32::WHITE, Color32::TRANSPARENT);
            paint_icon(ui, icon_rect.center(), icon, (26. * scale).max(21.), MUTED);
            if r.clicked() {
                self.dialog = Some(dialog);
            }
        }
        let checkpoint = if self.draft.is_some() {
            format!("Working draft · {}", v.name)
        } else {
            format!("Checkpoint {} · {}", filaments::short(&self.rev), v.name)
        };
        let text = Rect::from_min_max(
            pos2(rect.left(), y - 22.),
            pos2(
                rect.right() - if tools_y == y { 124. } else { 32. },
                y + 22.,
            ),
        );
        let r = hit(
            ui,
            text.with_max_x(text.right() + 28.),
            "change-checkpoint",
            "Choose checkpoint or working draft",
        )
        .on_hover_text(format!(
            "{checkpoint}\n{}\nChoose a branch, tag, checkpoint or draft",
            self.rev
        ));
        let color = if r.hovered() || r.has_focus() {
            ACCENT
        } else {
            MUTED
        };
        let width = caption(
            ui,
            text,
            &checkpoint,
            regular(if small { 17. } else { 25. * scale }),
            color,
        );
        paint_icon(
            ui,
            pos2(text.left() + width + 17., y),
            "chevron-down",
            20.,
            color,
        );
        if r.clicked() {
            self.dialog = Some(Dialog::Version);
        }
    }

    fn footer(&self, ui: &mut Ui, rect: Rect, scale: f32, valid: bool, exe: &str) -> Option<bool> {
        ui.painter()
            .hline(rect.x_range(), rect.top(), Stroke::new(1., LINE));
        let count = self.selected.len();
        let plural = if count == 1 { "" } else { "s" };
        let summary = if count == 0 {
            "Choose a build plate".to_owned()
        } else if !valid {
            format!("{count} plate{plural} · Check review")
        } else if self.draft.is_some() {
            format!("{count} plate{plural} · Draft snapshot + 3MF")
        } else {
            format!("{count} plate{plural} · 1 editable 3MF")
        };
        let narrow = rect.width() < 610.;
        let mini = rect.width() < 405.;
        let gap = if narrow { 8. } else { 22. * scale };
        let available = rect.width() - 2. * 12. - gap;
        let save_w = (206. * scale).min(available * 0.413);
        let open_w = (294. * scale).min(available - save_w);
        let save_label = if mini { "Save 3MF" } else { "Save 3MF only" };
        let open_label = if mini {
            "Open in Studio".into()
        } else {
            format!("Generate and open  {}", skin::glyph("arrow-up-right"))
        };
        let height = (59. * scale).max(44.);
        let y = if narrow {
            rect.bottom() - height - 10.
        } else {
            rect.center().y - height / 2.
        };
        let x = rect.right() - 14. - open_w - gap - save_w;
        let summary_rect = if narrow {
            Rect::from_min_max(rect.min + vec2(12., 0.), pos2(rect.right() - 8., y))
        } else {
            Rect::from_min_max(
                rect.min + vec2(31. * scale, 0.),
                pos2(x - 10., rect.bottom()),
            )
        };
        caption(
            ui,
            summary_rect,
            &summary,
            regular(if narrow { 16. } else { 23. * scale }),
            if valid {
                MUTED
            } else {
                ui.visuals().error_fg_color
            },
        );
        let mut result = None;
        for (primary, start, width, label, tip) in [
            (
                false,
                x,
                save_w,
                save_label,
                "Save the editable 3MF without opening Studio".to_owned(),
            ),
            (
                true,
                x + save_w + gap,
                open_w,
                open_label.as_str(),
                format!("Save an editable 3MF and open it with {exe}. This never starts a print."),
            ),
        ] {
            let mut cell = pane(
                ui,
                label,
                Rect::from_min_size(pos2(start, y), vec2(width, height)),
            );
            cell.set_clip_rect(ui.clip_rect().intersect(cell.max_rect().expand(2.)));
            if !valid || self.dialog.is_some() {
                cell.disable();
            }
            let r = skin::action(&mut cell, label, "", width, height, primary)
                .on_hover_text(tip)
                .on_disabled_hover_text(
                    "Choose nonempty plates, resolve fit errors and confirm filament slots.",
                );
            if r.clicked() && valid {
                result = Some(primary);
            }
        }
        result
    }
}
