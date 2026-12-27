//! One model surface for working designs, checkpoints and proposed edits.
use super::widgets::{hit, item, popup, rect, rule, surface, text, zone};
use super::*;
use crate::skin::{
    action, bold, paint_icon, regular, strong, AMBER, GREEN, LINE, MUTED, PAPER, SELECTED,
};
use egui::{vec2, Align, Rect, Sense, Stroke, StrokeKind, Ui};

mod branch;
mod branches;
pub(super) use branches::BranchReview;
mod canvas;
mod dimensions;
mod graph;
mod inspector;
mod panes;
pub(super) use panes::Panes;
mod placement;
mod plates;
mod timeline;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Dialog {
    Tools,
    History,
    Checkpoint,
    Branch,
    Tag,
    Discard,
}

/// A historical scene is detached from the editable bench. The worker resolves
/// a symbolic reference only once, then pins all further reads to its hash.
pub(super) struct Past {
    pub rev: String,
    pub design: Design,
    objects: Vec<Object>,
    errors: Vec<String>,
}
impl Past {
    pub(super) fn new(rev: String, design: Design) -> Result<Self> {
        let (objects, errors) = revisions::checked_objects(&design)?;
        Ok(Self {
            rev,
            design,
            objects,
            errors,
        })
    }
}

pub(super) struct ImportNotice {
    pub id: String,
    pub label: String,
    pub until: Option<f64>,
}

#[derive(Default)]
pub(super) struct State {
    pub past: Option<Past>,
    pub added: Option<ImportNotice>,
    pub dialog: Option<Dialog>,
    pub expanded: bool,
    branches_folded: bool,
    merge_picker: Option<egui::Id>,
    merge_filter: String,
    graph: bool,
    pub comparison_target: Option<String>,
    requests: std::collections::BTreeSet<String>,
    focus_name: bool,
    branch_message: String,
    size: Option<dimensions::EditSize>,
    size_folded: bool,
    placement: Option<placement::Placement>,
    overview: Option<plates::Overview>,
    pub branch_review: Option<Box<BranchReview>>,
}

fn name(raw: &str) -> &str {
    raw.strip_suffix(" (control)").unwrap_or(raw)
}
fn is_control(raw: &str) -> bool {
    raw.ends_with(" (control)")
}
pub(super) fn initial(d: &Design) -> usize {
    d.scene
        .parts
        .iter()
        .position(|p| is_control(&p.name))
        .unwrap_or(0)
}

struct Sheet<'a> {
    design: &'a Design,
    objects: &'a [Object],
    errors: &'a [String],
}
fn displayed<'a>(v: &'a View, preview: Option<&'a Preview>, past: Option<&'a Past>) -> Sheet<'a> {
    if let Some(p) = past {
        Sheet {
            design: &p.design,
            objects: &p.objects,
            errors: &p.errors,
        }
    } else if let Some(p) = preview {
        Sheet {
            design: p.design(),
            objects: &p.objects,
            errors: &p.errors,
        }
    } else {
        Sheet {
            design: &v.design,
            objects: &v.objects,
            errors: &v.fit,
        }
    }
}

impl App {
    pub(super) fn model_workspace(&mut self, ui: &mut Ui, v: &View) {
        let body = ui.max_rect();
        let assistant = self.panel == Panel::Assistant;
        let expanded = self.panel == Panel::History
            || self.model_state.expanded
            || self.model_state.past.is_some();
        let (left, right) = self.panes.widths(body, assistant, expanded);
        let history = left > 0.;
        if history {
            let pane = rect(body, 0., 0., left, body.height());
            let mut tree = zone(ui, "project tree", pane);
            self.timeline(&mut tree, v, expanded);
            rule(ui, pane.right_top(), pane.right_bottom());
        }
        if self.panes.inspector_hidden {
            let canvas = rect(body, left, 0., body.width() - left, body.height());
            self.canvas(&mut zone(ui, "plate", canvas), v);
        } else if body.width() >= 750. && body.height() >= 425. {
            let canvas = rect(body, left, 0., body.width() - left - right, body.height());
            let inspector = rect(body, body.width() - right, 0., right, body.height());
            self.canvas(&mut zone(ui, "plate", canvas), v);
            self.side(&mut zone(ui, "inspector", inspector), v);
            rule(ui, inspector.left_top(), inspector.left_bottom());
        } else if assistant && body.height() >= 550. {
            // The conversation scrolls on its own. Keep the composer and
            // a live view of the proposed plate together on narrow windows.
            let h = (body.height() * 0.38).min(body.height() - 386.).min(410.);
            let scene = rect(body, 0., 0., body.width(), h);
            let chat = rect(body, 0., h, body.width(), body.height() - h);
            self.canvas(&mut zone(ui, "plate", scene), v);
            self.side(&mut zone(ui, "inspector", chat), v);
            rule(ui, chat.left_top(), chat.right_top());
        } else {
            // In portrait keep the orbit target separate from the scrollbar.
            // The inspector can slide entirely above the canvas on a short window.
            egui::ScrollArea::vertical()
                .id_salt("portrait-workspace")
                .show(ui, |ui| {
                    let w = ui.available_width();
                    let h = (w * 0.94)
                        .clamp(345., 555.)
                        .min((body.height() - 100.).max(272.));
                    let (scene, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    self.canvas(&mut zone(ui, "plate", scene), v);
                    let (side, _) =
                        ui.allocate_exact_size(vec2(w, body.height().max(835.)), Sense::hover());
                    self.side(&mut zone(ui, "inspector", side), v);
                });
        }
        self.panes.dividers(ui, left, right);
        if self.panel == Panel::History
            && !Panes::can_show_history(body)
            && self.model_state.dialog.is_none()
        {
            self.model_state.dialog = Some(Dialog::History);
            self.panel = Panel::Model;
        }
        self.editor_dialog(ui.ctx(), v);
        self.placement_dialog(ui.ctx(), v);
        self.branch_dialog(ui.ctx());
        self.plate_overview(ui.ctx(), v);
    }

    fn side(&mut self, ui: &mut Ui, v: &View) {
        let bounds = ui.max_rect();
        let tabs = rect(bounds, 13., 17., bounds.width() - 26., 51.);
        ui.painter().rect_filled(tabs, 9, PAPER);
        let assistant = self.panel == Panel::Assistant;
        for (i, label) in ["Part", "Assistant"].iter().enumerate() {
            let w = tabs.width() / 2.;
            let half = rect(tabs, i as f32 * w, 0., w, tabs.height());
            let r = hit(ui, label, half, label);
            let selected = assistant == (i == 1);
            let radius = if i == 0 {
                egui::CornerRadius {
                    nw: 9,
                    sw: 9,
                    ..egui::CornerRadius::ZERO
                }
            } else {
                egui::CornerRadius {
                    ne: 9,
                    se: 9,
                    ..egui::CornerRadius::ZERO
                }
            };
            if selected || r.hovered() || r.has_focus() {
                ui.painter().rect_filled(
                    half,
                    radius,
                    if selected {
                        SELECTED
                    } else {
                        crate::skin::HOVER
                    },
                );
            }
            text(
                ui,
                half,
                Align::Center,
                label,
                if selected { bold(20.) } else { regular(20.) },
                INK,
            );
            if r.clicked() {
                self.panel = if i == 0 {
                    Panel::Model
                } else {
                    Panel::Assistant
                };
                self.model_state.expanded = self.model_state.past.is_some();
            }
        }
        ui.painter()
            .rect_stroke(tabs, 9, Stroke::new(1.1, LINE), StrokeKind::Inside);
        let w = tabs.width() / 2.;
        ui.painter().rect_filled(
            rect(
                tabs,
                if assistant { w } else { 3. },
                tabs.height() - 4.5,
                w - 3.,
                4.5,
            ),
            2.,
            ACTION,
        );
        let details = rect(
            bounds,
            18.,
            88.,
            bounds.width() - if assistant { 36. } else { 29. },
            bounds.height() - 107.,
        );
        let mut page = zone(ui, "details", details);
        if !assistant && self.model_state.past.is_some() {
            egui::ScrollArea::vertical()
                .id_salt("past")
                .show(&mut page, |ui| self.past_info(ui, v));
        } else if assistant {
            self.conversation(&mut page, v);
        } else {
            self.parts(&mut page, v);
        }
    }

    pub(super) fn open_editor(&mut self, d: Dialog) {
        if self.pending_preview() {
            return;
        }
        self.model_state.merge_picker = None;
        self.model_state.dialog = Some(d);
        self.model_state.focus_name = true;
        self.model_state.branch_message.clear();
        if matches!(d, Dialog::Branch | Dialog::Tag | Dialog::History) {
            self.comparison = None;
            self.ref_name.clear();
            self.revision = self
                .model_state
                .past
                .as_ref()
                .zip(self.view.as_deref())
                .map(|(p, v)| projects::checkpoint::Choice::at(&p.rev, v))
                .unwrap_or_default();
        }
    }

    fn editor_dialog(&mut self, ctx: &egui::Context, v: &View) {
        let Some(dialog) = self.model_state.dialog else {
            return;
        };
        let mut close = false;
        let wide = matches!(dialog, Dialog::Tools | Dialog::History);
        let modal=egui::Modal::new(egui::Id::new(("edit-dialog",dialog)))
            .frame(egui::Frame::window(&ctx.style()).inner_margin(22)).show(ctx,|ui|{
            ui.set_width((ctx.screen_rect().width()-66.).min(if wide {710.}else{488.}));
            ui.set_max_height(ctx.screen_rect().height()-76.);
            if self.busy {ui.disable();}
            let title=match dialog {
                Dialog::Tools=>"Part tools", Dialog::History=>"History tools",
                Dialog::Checkpoint=>"Save checkpoint", Dialog::Branch=>"Create branch",
                Dialog::Tag=>"Add tag", Dialog::Discard=>"Discard draft?",
            };
            ui.horizontal(|ui|{
                ui.label(strong(title,28.));
                ui.with_layout(egui::Layout::right_to_left(Align::Center),|ui|{
                    if ui.add(egui::Button::new(crate::skin::icon("x",25.)).frame(false)).on_hover_text("Close").clicked(){close=true;}
                });
            });
            ui.separator();
            egui::ScrollArea::vertical().max_height((ctx.screen_rect().height()-162.).max(130.)).show(ui,|ui|{
                match dialog {
                    Dialog::Tools=>{
                        self.inspector(ui,v);
                        if !matches!(self.panel,Panel::Model|Panel::History) || self.color_edit.is_some(){close=true;}
                    }
                    Dialog::History=>self.history(ui,v),
                    Dialog::Branch=>close |= self.branch_editor(ui,v),
                    Dialog::Discard=>{
                        ui.label("This removes the current branch’s saved draft and returns to the latest checkpoint.");
                        if action(ui,"Discard draft","trash-2",0.,46.,false).clicked(){
                            self.act("Discard draft", |b|{b.project.discard_draft()?; b.reload()?; Ok(note("Restored checkpoint"))});
                            close=true;
                        }
                    }
                    _=>{
                        let save=dialog==Dialog::Checkpoint;
                        if save&&!v.dirty {
                            ui.label("All changes are saved to the latest checkpoint.");
                            if action(ui,"View history","history",0.,44.,false).clicked(){self.open_editor(Dialog::History);}
                            return;
                        }
                        if !save {
                            ui.label("A tag names a saved checkpoint.");
                            if v.dirty {ui.weak("Your draft stays on the current branch. Save a checkpoint first to include those changes.");}
                        }
                        let label=if save{"What changed?"}else{"Tag name"};
                        let value=if save {&mut self.message}else{&mut self.ref_name};
                        let field=ui.add(line(value,ui.available_width()-28.).hint_text(label).margin(egui::Margin::symmetric(12,2)));
                        if self.model_state.focus_name{field.request_focus();self.model_state.focus_name=false;}
                        let enabled=!value.trim().is_empty();
                        if !save{self.revision.field(ui,v);}
                        let submit=ui.add_enabled_ui(enabled,|ui|action(ui,title,if save{"bookmark"}else{"tag"},ui.available_width(),48.,true)).inner;
                        if enabled&&(submit.clicked()||field.lost_focus()&&ui.input(|i|i.key_pressed(egui::Key::Enter))){
                            let name=self.ref_name.trim().to_owned();
                            let rev=self.revision.value().to_owned();
                            let message=self.message.trim().to_owned();
                            self.act(title, move|b| match dialog{
                                Dialog::Checkpoint=>Ok(note(format!("Committed {}",b.commit(&message)?))),
                                _=>{b.project.tag(&name,&rev)?;Ok(note(format!("Tagged {name}")))}
                            });
                            close=true;
                        }
                    }
                }
            });
        });
        if !self.busy && modal.should_close() || close || self.projects.switch.is_some() {
            self.model_state.dialog = None;
        }
    }
}
