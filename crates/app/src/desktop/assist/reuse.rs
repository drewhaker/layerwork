//! Match only against packaged or locally indexed models. Searching must
//! never forward the user's description or project data to a catalog.
use super::*;
use crate::{
    discovery::{self, public::Listing},
    document::Source,
    review::Base,
};
use std::path::Path;

#[derive(Clone, Copy)]
enum Match {
    Rack,
    Catalog(Listing),
}

pub(super) struct Offer {
    base: Base,
    prompt: String,
    model: Match,
    intent: Intent,
}

fn suggest(prompt: &str) -> Option<Match> {
    let prompt = prompt.to_ascii_lowercase();
    let words: Vec<_> = prompt
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    if prompt.contains("from scratch")
        || prompt.contains("do not import")
        || words.iter().any(|w| {
            matches!(
                *w,
                "edit"
                    | "delete"
                    | "remove"
                    | "resize"
                    | "change"
                    | "explain"
                    | "compare"
                    | "fix"
                    | "move"
                    | "existing"
                    | "without"
            )
        })
    {
        return None;
    }
    if words.contains(&"rack") && words.iter().any(|w| matches!(*w, "spice" | "jar" | "jars")) {
        return Some(Match::Rack);
    }
    if !words.iter().any(|w| {
        matches!(
            *w,
            "make" | "build" | "design" | "create" | "find" | "import"
        )
    }) {
        return None;
    }
    discovery::public::all()
        .find(|item| {
            let title = item
                .title
                .split('·')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            !title.is_empty() && title.split_whitespace().all(|w| words.contains(&w))
        })
        .map(Match::Catalog)
}

impl Match {
    fn source(self) -> Source {
        match self {
            Self::Rack => Source {
                author: "Layerwork contributors".into(),
                license: "Apache-2.0".into(),
                url: "https://github.com/drewhaker/layerwork/blob/0.21.0/fixtures/spice-rack.stl"
                    .into(),
                restrictions: "Preserve license and notices, identify changes.".into(),
                retrieved: discovery::today(),
                ..Default::default()
            },
            Self::Catalog(entry) => entry.source(),
        }
    }
    fn preview(self, b: &Bench, base: &Base, cancel: &AtomicBool) -> Result<Review> {
        anyhow::ensure!(
            &b.base()? == base,
            "The draft changed. Request a fresh preview."
        );
        let (file, model) = match self {
            Self::Rack => {
                let name = Path::new("spice-rack.stl");
                (
                    name,
                    layerwork_import::read_bytes(
                        name,
                        include_bytes!("../../../../../fixtures/spice-rack.stl").to_vec(),
                        1.,
                        cancel,
                    )?,
                )
            }
            Self::Catalog(entry) => (Path::new(entry.file), entry.download(cancel)?),
        };
        b.review_import(base.plate, file, 1., self.source(), model)
    }
}

impl App {
    pub(super) fn offer_reuse(&mut self, input: &Input) -> bool {
        let Some(v) = &self.view else {
            return false;
        };
        if v.readonly
            || self.assistant.media.count() > 0
            || self.model_state.past.is_some()
            || self.assistant.checkpoint.is_some()
            || !matches!(input.intent, Intent::Auto | Intent::Design)
            || !input.compare.is_empty()
            || policy::Policy::write_allowed(input.intent).is_err()
            || policy::Policy::write_allowed(Intent::Design).is_err()
        {
            return false;
        }
        let Some(model) = suggest(&input.prompt) else {
            return false;
        };
        self.assistant.reuse = Some(Offer {
            base: v.base.clone(),
            prompt: input.prompt.clone(),
            model,
            intent: input.intent,
        });
        true
    }

    pub(super) fn reuse_window(&mut self, ctx: &egui::Context, v: &View) {
        let Some(offer) = self.assistant.reuse.as_ref() else {
            return;
        };
        if offer.base != v.base
            || self.assistant.input.intent != offer.intent
            || self.assistant.dialog.is_some()
            || self.assistant.media.count() > 0
            || self.assistant.checkpoint.is_some()
            || self.concept.is_some()
            || self.model_state.past.is_some()
            || self.assistant.input.prompt != offer.prompt
            || self.preview.is_some()
        {
            self.assistant.reuse = None;
            return;
        }
        let model = offer.model;
        let source = model.source();
        let mut open = true;
        let mut import = false;
        let mut scratch = false;
        let mut cancel = false;
        egui::Window::new("Adapt an existing model?").collapsible(false).open(&mut open).default_width(370.).show(ctx,|ui|{
            match model {
                Match::Rack => {
                    ui.strong("Spice rack · bundled STL · 220 × 110 × 32 mm");
                    ui.label("A shallow tray with a 212 × 102 mm interior. For six jars in two rows, check that three diameters fit across and two fit front to back, with room for clearance. No individual sockets.");
                }
                Match::Catalog(entry) => {
                    ui.strong(format!("{} · {}",entry.title,entry.format()));
                    ui.label("The catalog title matches your request. Download from GitHub to check dimensions and printability in the preview.");
                }
            }
            ui.hyperlink_to(format!("{} · {}",source.author,source.license), &source.url);
            ui.label(match source.license.as_str() {
                "CC BY-SA" => "Keep attribution and share adaptations under the same license.",
                "BSD-2-Clause" => "Retain copyright, conditions and disclaimer.",
                "Apache-2.0" => "Keep license and notices, and identify changes.",
                _ => "Check the source license and sharing requirements before reuse."
            });
            ui.label("Import parts opens a preview. Confirm separately to add a copy to this plate.");
            ui.weak(format!("Start from scratch sends your message and project context to {} · {}",self.assistant.provider().name(),self.assistant.billing()));
            ui.horizontal_wrapped(|ui| {
                import=ui.add_enabled(!self.busy,egui::Button::new("Import parts")).clicked();
                scratch=ui.button("Start from scratch").on_hover_text("Continue with your current message and assistant settings").clicked();
                cancel=ui.button("Cancel").clicked();
            });
        });
        if !open || cancel || scratch || import {
            let base = offer.base.clone();
            self.assistant.reuse = None;
            if import {
                let intent = self.assistant.input.intent;
                self.stage_cancellable("Review suggested model", move |b, cancel| {
                    policy::Policy::write_allowed(intent)?;
                    policy::Policy::write_allowed(Intent::Design)?;
                    model.preview(b, &base, cancel)
                });
            } else if scratch {
                self.submit_design(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rack_is_an_attributed_copy_only_after_acceptance() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut b = Bench::create(&dir.path().join("Rack"), false, dir.path())?;
        let base = b.base()?;
        let model = suggest("Make me a six-jar rack").unwrap();
        let preview = || model.preview(&b, &base, &AtomicBool::new(false));
        drop(preview()?);
        assert!(base == b.base()?);
        let review = preview()?;
        b.accept(review)?;
        assert!(String::from_utf8(b.design.bytes()?)?.contains("fixtures/spice-rack.stl"));
        assert!(model.preview(&b, &base, &AtomicBool::new(false)).is_err());
        Ok(())
    }

    #[test]
    fn declines_edits_and_unrelated_requests_bypass_search() {
        assert!(suggest("build a six-jar rack from scratch").is_none());
        assert!(suggest("resize the spice rack").is_none());
        assert!(suggest("make something new").is_none());
        assert!(matches!(suggest("design a torus"), Some(Match::Catalog(_))));
    }
}
