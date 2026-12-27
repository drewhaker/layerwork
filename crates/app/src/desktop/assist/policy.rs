//! Policy is local. Do not send it, provider configuration, or destination
//! identifiers to a model. Recheck at dispatch and at the mutation boundary.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, Debug)]
enum Access {
    Deny,
    Read,
    #[default]
    Ask,
    Execute,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq)]
struct Rule {
    access: Access,
    route: Option<(Provider, String)>,
}

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Policy {
    tasks: BTreeMap<String, Rule>,
}

fn task(intent: Intent) -> &'static str {
    match intent {
        Intent::Auto => "Conversation",
        Intent::Inspect => "Inspection",
        Intent::Reference => "Reference photos",
        Intent::Design => "Model edits",
        Intent::History => "Project history",
        Intent::Label => "Filament labels",
        Intent::Test => "Print records",
        Intent::Export => "Export review",
    }
}

impl Policy {
    fn path() -> Result<PathBuf> {
        Ok(crate::platform::config_dir()?.join("assistant-permissions.json"))
    }
    pub(crate) fn read() -> Result<Self> {
        match std::fs::read(Self::path()?) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)
                .context("Repair invalid assistant permissions in Advanced AI")?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }
    fn rule(&self, intent: Intent) -> Rule {
        self.tasks.get(task(intent)).cloned().unwrap_or_default()
    }
    pub(super) fn require(&self, intent: Intent, write: bool) -> Result<()> {
        match self.rule(intent).access {
            Access::Deny => anyhow::bail!("{} is disabled in Advanced AI.", task(intent)),
            Access::Read if write => anyhow::bail!("{} is read only in Advanced AI.", task(intent)),
            _ => Ok(()),
        }
    }
    pub(crate) fn write_allowed(intent: Intent) -> Result<()> {
        Self::read()?.require(intent, true)
    }
    pub(crate) fn direct_allowed(intent: Intent) -> Result<bool> {
        Ok(Self::read()?.rule(intent).access == Access::Execute)
    }
}

impl Assistant {
    fn active_model(&self) -> String {
        if self.provider() == Provider::ChatGPT {
            self.model
                .as_ref()
                .map(|model| model.slug.clone())
                .unwrap_or_default()
        } else {
            self.choice.model.clone()
        }
    }

    pub(super) fn check_route(&self, intent: Intent) -> Result<()> {
        let policy = Policy::read()?;
        policy.require(intent, false)?;
        if let Some((provider, model)) = policy.rule(intent).route {
            anyhow::ensure!(
                self.provider() == provider && model == self.active_model(),
                "For {}, select {} · {} in Manage account and send again. Nothing was sent.",
                task(intent),
                provider.name(),
                model
            );
        }
        Ok(())
    }

    pub(in crate::desktop) fn policy_ui(&mut self, ui: &mut egui::Ui) {
        ui.heading("Task permissions");
        ui.label("Read allows explanations. Ask requires a preview. Execute permits direct edits when enabled. Shared profiles and geometry repairs always need approval.");
        ui.label(
            "Pin the current provider and model to a task to prevent sending it anywhere else.",
        );
        let mut policy = match Policy::read() {
            Ok(p) => p,
            Err(_) => {
                ui.label("Permissions unavailable. Restore assistant-permissions.json to resume.");
                return;
            }
        };
        let original = policy.clone();
        for intent in [
            Intent::Auto,
            Intent::Inspect,
            Intent::Design,
            Intent::Reference,
            Intent::History,
            Intent::Test,
            Intent::Label,
            Intent::Export,
        ] {
            let label = task(intent);
            let mut rule = policy.rule(intent);
            ui.push_id(label, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.strong(label);
                    egui::ComboBox::from_id_salt("permission")
                        .selected_text(format!("{:?}", rule.access))
                        .show_ui(ui, |ui| {
                            for level in [Access::Deny, Access::Read, Access::Ask, Access::Execute]
                            {
                                ui.selectable_value(&mut rule.access, level, format!("{level:?}"));
                            }
                        });
                    if let Some((provider, model)) = &rule.route {
                        ui.label(format!("{} · {}", provider.name(), model));
                        if ui.button("Use global").clicked() {
                            rule.route = None;
                        }
                    } else {
                        let model = self.active_model();
                        if ui
                            .add_enabled(
                                !model.is_empty(),
                                egui::Button::new(format!(
                                    "Pin {} · {model}",
                                    self.provider().name()
                                )),
                            )
                            .clicked()
                        {
                            rule.route = Some((self.provider(), model));
                        }
                    }
                });
            });
            if rule != policy.rule(intent) {
                policy.tasks.insert(label.to_owned(), rule);
            }
        }
        if policy != original {
            let save = || -> Result<()> {
                preferences::write_config(&Policy::path()?, &serde_json::to_vec(&policy)?)
            };
            match save() {
                Ok(()) => self.invalidate(),
                Err(_) => {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "Failed to save permissions. Check the settings directory.",
                    );
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permissions_check_actual_operation_even_in_auto() {
        let mut p = Policy::default();
        p.tasks.insert(
            task(Intent::History).to_owned(),
            Rule {
                access: Access::Read,
                route: None,
            },
        );
        assert!(p.require(Intent::Auto, false).is_ok());
        assert!(p.require(Intent::History, false).is_ok());
        assert!(p.require(Intent::History, true).is_err());
        assert!(p.require(Intent::Design, true).is_ok());
    }
}
