//! Restore the local session independently of project work. Opening a file
//! must neither cancel a keyring read nor wait on an unlock prompt.
use super::*;

#[cfg(test)]
mod tests;

#[derive(Default)]
pub(super) enum Lookup {
    #[default]
    Pending,
    Reading {
        receiver: mpsc::Receiver<Result<Vec<Account>>>,
        cancel: Arc<AtomicBool>,
        trace: Trace,
    },
    Failed(String),
    Done,
}

impl Drop for Lookup {
    fn drop(&mut self) {
        if let Self::Reading { cancel, trace, .. } = self {
            cancel.store(true, Ordering::Release);
            trace.cancel("Saved account lookup interrupted");
        }
    }
}

impl Assistant {
    #[cfg(test)]
    pub(in crate::desktop) fn use_offline_fixture(&mut self) {
        self.lookup = Lookup::Failed("The test keyring is offline.".into());
    }

    pub(in crate::desktop) fn checking_accounts(&self) -> bool {
        matches!(self.lookup, Lookup::Reading { .. })
    }

    pub(super) fn read_accounts(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        self.lookup = Lookup::Reading {
            receiver,
            cancel: cancel.clone(),
            trace: self.log.start("Check saved ChatGPT accounts"),
        };
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = sender.send(chat::accounts(&cancel));
            ctx.request_repaint();
        });
    }

    pub(super) fn restore_account(&mut self, ctx: &egui::Context, visible: bool) {
        match &mut self.lookup {
            Lookup::Pending if visible && self.flight.is_none() => self.read_accounts(ctx),
            Lookup::Reading {
                receiver, trace, ..
            } => {
                let result = match receiver.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => Err(anyhow!("Keyring worker stopped")),
                    Ok(result) => result,
                };
                // A completed read must not be recorded as interrupted on drop.
                let trace = std::mem::take(trace);
                match result {
                    Ok(accounts) => {
                        self.lookup = Lookup::Done;
                        self.restore_selection(accounts);
                        trace.succeed(if self.accounts.is_empty() {
                            "No saved accounts"
                        } else if !self.connected() {
                            "No active account with plan access"
                        } else if self.model.is_none() {
                            "Account restored. Choose a model before sending"
                        } else {
                            "Saved account and model restored"
                        });
                    }
                    Err(error) => {
                        trace.failed(&error);
                        self.lookup = Lookup::Failed(format!("{error:#}"));
                    }
                }
            }
            _ => {}
        }
    }

    fn restore_selection(&mut self, accounts: Vec<Account>) {
        // Refreshing the list must never silently switch this window to
        // another account, even if its original session has since expired.
        let active = accounts.iter().find(|a| {
            a.signed_in
                && self
                    .current
                    .as_ref()
                    .map_or(a.selected, |old| old.id == a.id)
        });
        fn identity(a: &Account) -> (&str, bool) {
            (&a.id, a.plan_enabled)
        }
        if self.current.as_ref().map(identity) != active.map(identity) {
            if self.current.is_some() {
                self.forget_history();
                self.invalidate();
            }
            self.weekly = Default::default();
            self.models.clear();
        }
        self.current = active.cloned();
        self.accounts = accounts;
        self.restore_model();
    }

    pub(super) fn lookup_ui(&mut self, ui: &mut egui::Ui) -> bool {
        match &self.lookup {
            Lookup::Reading { .. } => {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label("Reading saved ChatGPT accounts…");
                    if ui.button("Cancel").clicked() {
                        self.lookup = Lookup::Done;
                    }
                });
                true
            }
            Lookup::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
                ui.label("Choose Saved accounts to retry. You can keep working offline.");
                false
            }
            _ => false,
        }
    }

    // No catalog is fetched on restore. Once loaded, it takes precedence
    // over the cached label. A missing choice requires an explicit replacement.
    pub(super) fn restore_model(&mut self) {
        self.model = self
            .current
            .as_ref()
            .filter(|a| a.plan_enabled)
            .and_then(|a| a.model.clone());
        if let Some(saved) = &self.model {
            if !self.models.is_empty() {
                self.model = self.models.iter().find(|m| m.slug == saved.slug).cloned();
                if self.model.is_none() {
                    self.status = "Your saved model is unavailable. Choose another model.".into();
                }
            }
        }
    }

    pub(super) fn apply_models(&mut self, ctx: &egui::Context, models: Vec<Model>) {
        self.models = models;
        if self.current.as_ref().is_some_and(|a| a.model.is_none()) {
            self.model = self.models.first().cloned();
            self.save_model(ctx);
        } else {
            self.restore_model();
        }
    }

    fn save_model(&mut self, ctx: &egui::Context) {
        let (Some(account), Some(model)) = (&self.current, self.model.clone()) else {
            return;
        };
        let id = account.id.clone();
        self.start(ctx, "Saving model choice", move |flag| {
            chat::remember_model(&id, &model, flag).context("Could not remember the model")?;
            Ok(ResultData::ModelSaved(model))
        });
    }

    pub(super) fn model_picker(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.strong("Using ChatGPT plan");
            usage(ui);
            let button = if self.models.is_empty() {
                "Load models"
            } else {
                "Refresh models"
            };
            if ui.button(button).clicked() {
                self.fetch_models(ui.ctx());
            }
            if self.models.is_empty() {
                if let Some(saved) = &self.model {
                    ui.label(&saved.display_name);
                }
                return;
            }
            let mut changed = false;
            egui::ComboBox::from_id_salt("chatgpt-model")
                .selected_text(
                    self.model
                        .as_ref()
                        .map_or("Choose model", |m| &m.display_name),
                )
                .show_ui(ui, |ui| {
                    for model in &self.models {
                        changed |= ui
                            .selectable_value(
                                &mut self.model,
                                Some(model.clone()),
                                &model.display_name,
                            )
                            .changed();
                    }
                });
            if changed {
                self.save_model(ui.ctx());
            }
        });
    }
}
