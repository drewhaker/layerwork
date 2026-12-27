use super::*;
use crate::assistant::profile::Change;

impl App {
    pub(super) fn filament_approval(&mut self, ui: &mut egui::Ui) {
        let Some(p) = self
            .assistant
            .approval
            .as_mut()
            .and_then(|p| p.profile_mut())
        else {
            return;
        };
        let mut apply = false;
        let mut reject = false;
        ui.group(|ui|{
            ui.strong("Shared filament library");
            if p.refreshed { ui.colored_label(ui.visuals().warn_fg_color,"The library changed. Nothing saved. Check the updated comparison and apply again."); }
            if p.editing {
                match &mut p.change {
                    Change::Create{name,family,hex,nozzle_c,bed_c}=>{
                        for (label,text) in [("Profile",name),("Material",family),("Hex color",hex)]{
                            ui.label(label); ui.text_edit_singleline(text);
                        }
                        ui.add(egui::DragValue::new(nozzle_c).prefix("Nozzle ").suffix(" °C"));
                        ui.add(egui::DragValue::new(bed_c).prefix("Bed ").suffix(" °C"));
                    }
                    Change::Color{field,value,..}|Change::Parent{field,value,..}=>{
                        ui.label(format!("Proposed {}",field.label()));
                        ui.add(egui::DragValue::new(value).speed(0.1));
                    }
                }
            }
            let comparison=p.comparison();
            match &comparison {
                Ok(plan)=>{
                    ui.strong(&plan.scope);
                    ui.label(&plan.setting);
                    ui.label(format!("Affected colors · {}",if plan.affected.is_empty() {"No inherited colors".to_owned()}else{plan.affected.join(", ")}));
                    if !plan.exceptions.is_empty(){ui.label(format!("Custom values retained · {}",plan.exceptions.join(", ")));}
                }
                Err(e)=>{ui.colored_label(ui.visuals().error_fg_color,format!("{e:#}"));}
            }
            if let Some(source)=&p.source_url {ui.small(format!("Assistant citation · {source} (unverified)"));}
            else {ui.small("No research source provided.");}
            ui.small("Saves to the library only. Existing project files keep their settings.");
            ui.horizontal_wrapped(|ui|{
                ui.add_enabled_ui(comparison.is_ok() && !self.busy,|ui|{
                    apply=crate::skin::action(ui,"Apply","check",0.,41.,true).clicked();
                });
                if ui.button(if p.editing{"Done"}else{"Edit"}).clicked(){p.editing = !p.editing;}
                reject=ui.button("Reject").clicked();
            });
        });
        if reject {
            self.assistant.discard_suggestion();
        } else if apply {
            let (Some(mut pending), Some(packet)) =
                (self.assistant.approval.take(), self.assistant.packet.take())
            else {
                return;
            };
            let trace = self
                .log
                .user_action("Approve shared filament change", Some(&packet.trace));
            self.assistant.invalidate();
            self.act(trace, move |b| {
                policy::Policy::write_allowed(Intent::Auto)?;
                policy::Policy::write_allowed(Intent::Label)?;
                if pending.apply_profile(b)? {
                    Ok(note(
                        "Shared filament saved. Existing project files are unchanged.",
                    ))
                } else {
                    Ok(Notice {
                        assistant: Some(Update::Approval(pending, packet)),
                        destination: Some(Panel::Assistant),
                        ..note("Library changed. Review again before applying.")
                    })
                }
            });
        }
    }
}
