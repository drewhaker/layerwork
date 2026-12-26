use super::*;
use egui::{ColorImage, Pos2, TextureHandle};

fn grain() -> ColorImage {
    let mut img = ColorImage::new([1536, 48], Color32::TRANSPARENT);
    let mut seed = 1590u32;
    for y in 0..48 {
        let v = y as f32;
        let top = y < 29;
        let inset = if top {
            (29. - v) * 1.1
        } else {
            (v - 41.).max(0.).powi(2) * 0.093
        };
        for x in 0..1536 {
            if (x.min(1535 - x) as f32) < inset {
                continue;
            }
            let u = x as f32;
            let wave = v + 0.97 * (u * 0.018 + (v * 0.24).sin()).sin() + 0.3 * (u * 0.032).sin();
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let noise = (seed >> 24) as f32 * 0.032 - 4.;
            let texture = noise + 4. * (wave * 2.3).sin() + 3.5 * (wave * 1.1 + 0.009 * u).cos();
            let (base, edge) = if top {
                ([241., 225., 204.], v * 0.18)
            } else {
                (
                    [208., 178., 144.],
                    25. * (-0.14 * (v - 30.).powi(2)).exp() - (v - 40.).max(0.) * 3.4,
                )
            };
            let [r, g, b] = base.map(|c| (c + edge + texture) as u8);
            img[(x, y)] = Color32::from_rgb(r, g, b);
        }
    }
    img
}

fn wood(ui: &Ui, rect: Rect) {
    let id = egui::Id::new("shelf-wood");
    let tex = ui
        .ctx()
        .data(|d| d.get_temp::<TextureHandle>(id))
        .unwrap_or_else(|| {
            let opts =
                egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear));
            let t = ui.ctx().load_texture("Maple shelf", grain(), opts);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        });
    let shadow = egui::epaint::Shadow {
        offset: [0, 14],
        blur: 19,
        spread: 1,
        color: Color32::from_black_alpha(63),
    };
    ui.painter()
        .add(shadow.as_shape(rect.shrink2(vec2(7., 4.)), 12.));
    ui.painter().image(
        tex.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)),
        Color32::WHITE,
    );
}

fn add_new(ui: &Ui, rect: Rect) -> bool {
    let response = ui
        .interact(rect, ui.id().with("add-filament"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            ui.is_enabled(),
            "Add new filament",
        )
    });
    let active = response.hovered() || response.has_focus();
    if active {
        ui.painter().rect_filled(rect, 14., skin::SELECTED);
    }
    let radius = 14.;
    let mut path = Vec::new();
    for (i, pt) in [
        rect.right_top() + vec2(-radius, radius),
        rect.right_bottom() + vec2(-radius, -radius),
        rect.left_bottom() + vec2(radius, -radius),
        rect.left_top() + vec2(radius, radius),
    ]
    .into_iter()
    .enumerate()
    {
        for step in 0..=10 {
            let theta = (i as f32 - 1. + step as f32 * 0.1) * std::f32::consts::FRAC_PI_2;
            path.push(pt + vec2(theta.cos(), theta.sin()) * radius);
        }
    }
    path.push(path[0]);
    ui.painter().extend(egui::Shape::dashed_line(
        &path,
        Stroke::new(1.4, if active { skin::ACTION } else { skin::BORDER }),
        9.,
        6.,
    ));
    skin::paint_icon(ui, rect.center() - vec2(0., 13.), "plus", 34., skin::INK);
    ui.painter().text(
        rect.center() + vec2(0., 20.),
        Align2::CENTER_CENTER,
        if rect.width() < 72. { "Add" } else { "Add new" },
        skin::regular(if rect.width() < 90. { 16. } else { 18. }),
        skin::INK,
    );
    response.clicked()
}

fn caption(ui: &Ui, area: Rect, center: f32, name: &str, linked: bool) {
    let (background, ink) = if linked {
        (skin::TOP, Color32::WHITE)
    } else {
        (skin::SELECTED, skin::INK)
    };
    let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), skin::bold(17.), ink);
    job.wrap = egui::text::TextWrapping::truncate_at_width((area.width() - 30.).max(1.));
    let label = ui.fonts(|fonts| fonts.layout_job(job));
    let width = (label.size().x + 28.).min(area.width() - 2.);
    let x = center.clamp(area.left() + width * 0.5, area.right() - width * 0.5);
    let rect = Rect::from_center_size(pos2(x, area.top() + 19.), vec2(width, 36.));
    if label.elided {
        let caption = ui.interact(rect, ui.id().with("shelf-caption"), Sense::click());
        caption.widget_info(|| {
            egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), name)
        });
        if caption.hovered() || caption.has_focus() || caption.clicked() {
            caption.show_tooltip_ui(|ui| {
                ui.set_max_width(area.width().min(460.));
                ui.add(egui::Label::new(name).wrap());
            });
        }
    }
    let shadow = egui::epaint::Shadow {
        offset: [0, 4],
        blur: 12,
        spread: 0,
        color: Color32::from_black_alpha(54),
    };
    ui.painter().add(shadow.as_shape(rect, 9.));
    ui.painter().rect_filled(rect, 9., background);
    let tip = pos2(center, rect.bottom());
    ui.painter().add(egui::Shape::convex_polygon(
        vec![tip - vec2(8., 1.), tip + vec2(8., -1.), tip + vec2(0., 7.)],
        background,
        Stroke::NONE,
    ));
    ui.painter().with_clip_rect(rect.shrink(3.)).galley(
        rect.left_center() + vec2(14., -label.size().y / 2.),
        label,
        ink,
    );
}

impl Browser {
    pub(super) fn shelf(&mut self, ui: &mut Ui, rows: &[&Filament], stock: &Stock) -> bool {
        let width = ui.available_width();
        let compact = width < 540.;
        let height = (width * 0.117).clamp(if compact { 104. } else { 133. }, 166.);
        let (area, _) = ui.allocate_exact_size(vec2(width, height + 90.), Sense::hover());
        let base = area.bottom() - 36.;
        let board = Rect::from_min_size(pos2(area.left() - 5., base - 16.), vec2(width + 10., 33.));
        wood(ui, board);
        let step = height * 0.625;
        let inset = if compact { 7. } else { 20. };
        let items = ((width - 2. * inset) / step).floor() as usize;
        let overflow = !rows.is_empty() && rows.len() + 1 > items;
        let gutter = if overflow { 44. } else { 0. };
        let usable = width - 2. * inset - 2. * gutter;
        let capacity = ((usable / step).floor() as usize).saturating_sub(1).max(1);
        let last_page = rows.len().saturating_sub(1) / capacity;
        let mut page = rows
            .iter()
            .position(|f| f.id == self.selected)
            .map_or(0, |i| i / capacity);
        if overflow {
            for (next, name) in [(false, "chevron-left"), (true, "chevron-right")] {
                let left = if next {
                    area.right() - 44.
                } else {
                    area.left()
                };
                let r = Rect::from_min_size(pos2(left, base - height * 0.5 - 24.), vec2(44., 48.));
                let response = ui
                    .interact(r, ui.id().with(name), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                response.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::WidgetType::Button,
                        ui.is_enabled(),
                        if next {
                            "Next spools"
                        } else {
                            "Previous spools"
                        },
                    )
                });
                if response.hovered() || response.has_focus() {
                    ui.painter().rect_filled(r, 8., skin::SELECTED);
                }
                skin::paint_icon(ui, r.center(), name, 28., skin::ACTION);
                if response.clicked() {
                    page = if next {
                        (page + 1) % (last_page + 1)
                    } else {
                        page.checked_sub(1).unwrap_or(last_page)
                    };
                    self.selected.clone_from(&rows[page * capacity].id);
                }
            }
        }
        let shown: Vec<_> = rows.iter().skip(page * capacity).take(capacity).collect();
        let step = ((usable - 9.) / (shown.len() + 1) as f32).min(height * 0.85);
        let start = area.left() + inset + gutter;
        let middle = |i: usize| start + step * (i as f32 + 0.5);
        let body_height = height.min(step * 1.63);
        let mut selected = None;
        let mut title = None;
        let mut hovered = None;
        for (i, &f) in shown.iter().enumerate() {
            let x = middle(i);
            let target = Rect::from_center_size(
                pos2(x, base - body_height * 0.5),
                vec2(step, body_height + 12.),
            );
            let response = ui
                .interact(target, ui.id().with(&f.id), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            if response.clicked() {
                self.selected.clone_from(&f.id);
            }
            let active = self.selected == f.id;
            let hover = response.hovered() || response.has_focus();
            let physical = stock.stock_label(&f.id);
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::WidgetType::SelectableLabel,
                    ui.is_enabled(),
                    active,
                    physical
                        .map_or_else(|| f.name.clone(), |label| format!("{label} · {}", f.name)),
                )
            });
            let h = body_height
                + if active {
                    18.
                } else if hover {
                    8.
                } else {
                    0.
                };
            let rect = Rect::from_center_size(
                pos2(x, base - h * 0.5 + if active { 6. } else { 0. }),
                vec2(h * 0.69, h),
            );
            if active || hover {
                let label = physical.unwrap_or(&f.name);
                if hover {
                    hovered = Some((x, label));
                } else {
                    title = Some((x, label));
                }
            }
            if active {
                selected = Some((rect, color(f)));
            } else {
                spool::paint(ui, rect, color(f));
            }
        }
        if let Some((rect, ink)) = selected {
            let shadow = egui::epaint::Shadow {
                offset: [0, 3],
                blur: 26,
                spread: 3,
                color: if self.linked {
                    skin::AMBER.gamma_multiply(0.46)
                } else {
                    skin::ACTION.gamma_multiply(0.15)
                },
            };
            ui.painter()
                .add(shadow.as_shape(rect.shrink2(vec2(4., 3.)), 32.));
            spool::paint(ui, rect, ink);
            let bar = Rect::from_center_size(
                pos2(rect.center().x, base + 22.),
                vec2(rect.width() * 0.84, 5.),
            );
            ui.painter().add(shadow.as_shape(bar, 3.));
            if self.linked {
                ui.painter().rect_filled(bar.expand(3.), 6., Color32::WHITE);
            }
            ui.painter().rect_filled(bar, 3., skin::ACTION);
        }
        if let Some((x, name)) = hovered.or(title) {
            caption(ui, area, x, name, self.linked);
        }
        let rect = Rect::from_center_size(
            pos2(middle(shown.len()) + 9., base - body_height * 0.5),
            vec2(step.min(112.) - 8., body_height - 12.),
        );
        add_new(ui, rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_captions_are_ellipsized_inside_the_shelf_with_the_full_text_retained() {
        let ctx = egui::Context::default();
        skin::install(&ctx);
        let name = "PLA · Sapphire blue satin high speed · 1.75 mm · Batch 22";
        for width in [320., 440., 1459.] {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 400.))),
                ..Default::default()
            };
            let show = |ctx: &egui::Context| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let area = ui.available_rect_before_wrap();
                    caption(ui, area, area.left() + 40., name, false);
                });
            };
            let frame = ctx.run(raw.clone(), show);
            let text = frame
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.text() == name => Some(t),
                    _ => None,
                })
                .unwrap();
            assert_eq!(text.galley.elided, width < 500.);
            assert_eq!(text.galley.rows.len(), 1);
            assert!(text.pos.x + text.galley.size().x <= width - 14.);
            if text.galley.elided {
                let pointer = egui::RawInput {
                    events: vec![egui::Event::PointerMoved(pos2(80., 25.))],
                    ..raw
                };
                // Let the tooltip finish its egui sizing and fade-in frames.
                for _ in 0..8 {
                    let _ = ctx.run(pointer.clone(), show);
                }
                let open = ctx.run(pointer, show);
                assert!(open.shapes.iter().any(|s| matches!(&s.shape,
                    egui::Shape::Text(t) if t.galley.text() == name
                        && !t.galley.elided && t.pos.x + t.galley.size().x <= width)));
            }
        }
    }
}
