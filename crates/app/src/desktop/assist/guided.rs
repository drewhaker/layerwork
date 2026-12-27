//! Local help uses the F1 lessons and the same workspace navigation as
//! the rail. The guide cannot submit an edit or grant a permission.
use super::*;

impl App {
    pub(super) fn offer_help(&mut self, input: &Input, trace: &Trace) -> bool {
        if !matches!(input.intent, Intent::Auto | Intent::Inspect)
            || self.assistant.checkpoint.is_some()
            || !input.compare.is_empty()
        {
            return false;
        }
        let Some(topic) = help::topic(&input.prompt) else {
            return false;
        };
        if let Err(e) = policy::Policy::read().and_then(|p| p.require(input.intent, false)) {
            trace.blocked("Assistant help disabled");
            self.status = format!("{e}. Open Help with F1 instead.");
            return true;
        }
        let answer = help::Tutorial::explain(topic);
        let a = &mut self.assistant;
        a.question = std::mem::take(&mut a.input.prompt);
        a.remember(&answer);
        a.answer = answer;
        trace.succeed("Local walkthrough offered. Nothing sent or changed.");
        true
    }

    pub(super) fn guide_buttons(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(topic) = help::topic(&self.assistant.question) else {
            return false;
        };
        ui.small("Guidance only · Nothing will be applied");
        if topic == "Filaments" {
            if self.model_state.past.is_some()
                || !self.can_guide_filament()
                || self.preview.is_some()
            {
                ui.label("Finish your current review or return to the latest draft first. The F1 steps are available here.");
            } else if ui.button("Show temperature controls").clicked() {
                self.navigate(Panel::Materials);
                let prompt = self.assistant.question.to_lowercase();
                let bed = usize::from(prompt.contains("bed"));
                let first =
                    usize::from(prompt.contains("first layer") || prompt.contains("first-layer"));
                self.tutorial.temperature =
                    (self.panel == Panel::Materials).then_some(bed + first * 2);
                return true;
            }
        }
        if ui.link(format!("F1 guide · {topic}")).clicked() {
            self.tutorial.jump(topic);
            return true;
        }
        false
    }

    /// Leave an unsent draft for the user to finish. Sending uses the ordinary
    /// policy checks, provider selection and per-proposal consent in chat.
    pub(in crate::desktop) fn draft_temperature_request(&mut self, name: &str, target: &str) {
        self.navigate(Panel::Assistant);
        let a = &mut self.assistant;
        if a.input.prompt.trim().is_empty() {
            a.input.intent = Intent::Auto;
            a.input.prompt = format!("Change only the {target} temperature for {name} to ");
        }
        a.focus_prompt = true;
    }
}
