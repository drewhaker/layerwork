//! Three-way project merges over stable part IDs. A part travels with its
//! placement, material assignments, color plan, inlay and source records.
//! The display plate is a view choice, never the scope of a merge.
use super::*;
use crate::{colors::ColorPlan, compare, materials::Inlay, review::Base, workbench::Bench};
use layerwork_domain::Part;
use layerwork_storage::MergeHeads;

#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Side {
    Destination,
    Branch,
}

pub(crate) struct Conflict {
    key: String,
    pub title: String,
    pub destination: String,
    pub branch: String,
    pub choice: Option<Side>,
}

pub(crate) struct Preview {
    pub design: Design,
    pub changes: Vec<String>,
}

pub(crate) struct MergeReview {
    pub heads: MergeHeads,
    pub conflicts: Vec<Conflict>,
    pub preview: Option<Preview>,
    owner: Base,
    answers: BTreeMap<String, Side>,
}

impl MergeReview {
    fn choices(&self) -> BTreeMap<String, Side> {
        self.conflicts
            .iter()
            .filter_map(|c| c.choice.map(|side| (c.key.clone(), side)))
            .collect()
    }
    pub fn ready(&self) -> bool {
        self.preview.is_some() && self.answers == self.choices()
    }
}

impl Bench {
    pub fn preview_merge(&self, name: &str, destination: &str) -> Result<MergeReview> {
        self.writable()?;
        let heads = self.project.preview_merge_into(name, destination)?;
        self.resolve_merge(MergeReview {
            heads,
            conflicts: vec![],
            preview: None,
            owner: self.base()?,
            answers: BTreeMap::new(),
        })
    }

    pub fn resolve_merge(&self, mut review: MergeReview) -> Result<MergeReview> {
        self.writable()?;
        ensure!(
            self.base()? == review.owner
                && self
                    .project
                    .preview_merge_into(&review.heads.source, &review.heads.destination)?
                    == review.heads,
            "The project changed. Preview the merge again."
        );
        review.preview = None;
        let load = |id: &str| Design::read_supported(&self.project.scene(id)?);
        let base = load(&review.heads.base)?;
        let destination = load(&review.heads.target)?;
        let branch = load(&review.heads.incoming)?;
        review.answers = review.choices();
        let mut resolver = Resolver {
            answers: &review.answers,
            conflicts: vec![],
        };
        let design = resolver.combine(&base, &destination, &branch)?;
        // Never approve a provisional choice. A resolution changes the actual
        // merged geometry, so calculate and show a fresh preview first.
        if resolver.conflicts.iter().all(|c| c.choice.is_some()) {
            design.validate()?;
            review.preview = Some(Preview {
                changes: changes(&destination, &design),
                design,
            });
        }
        review.conflicts = resolver.conflicts;
        review.answers = review.choices();
        Ok(review)
    }

    pub fn merge_into(&mut self, review: MergeReview) -> Result<String> {
        self.writable()?;
        ensure!(
            self.base()? == review.owner,
            "The draft changed. Preview the merge again."
        );
        ensure!(
            review.ready(),
            "Choose each resolution and preview the complete merge first."
        );
        let design = review.preview.context("Missing merge preview")?.design;
        design.supported()?;
        design.validate()?;
        let commit = self.project.merge_into(&review.heads, &design.bytes()?)?;
        self.reload()
            .context("The merge was saved. Reopen the project to refresh it.")?;
        Ok(commit)
    }
}

fn changes(destination: &Design, merged: &Design) -> Vec<String> {
    let mut result = compare::revisions(destination, merged);
    if destination.sources != merged.sources
        || destination.origin_refs != merged.origin_refs
        || destination.origins != merged.origins
    {
        result.push("Imported files or source information changed".into());
    }
    for id in destination
        .profiles
        .keys()
        .chain(merged.profiles.keys())
        .collect::<BTreeSet<_>>()
    {
        match (destination.profiles.get(id), merged.profiles.get(id)) {
            (None, Some(f)) => result.push(format!("Added filament · {}", f.name)),
            (Some(f), None) => result.push(format!("Removed filament · {}", f.name)),
            (Some(old), Some(f)) if old != f => {
                result.push(format!("Updated filament · {}", f.name))
            }
            _ => {}
        }
    }
    if result.is_empty() && !destination.plates().eq(merged.plates()) {
        result.push("Plate layout changed".into());
    }
    if destination.active != merged.active {
        result.push(format!("Opens on plate {}", merged.plate()));
    }
    result
}

#[derive(Clone, Copy, PartialEq)]
struct Item<'a> {
    part: Option<(usize, &'a Part)>,
    cad: Option<&'a String>,
    hash: Option<&'a String>,
    key: Option<&'a String>,
    source: Option<&'a Source>,
    colors: Option<&'a ColorPlan>,
    inlay: Option<&'a Inlay>,
}

type Plates<'a> = BTreeMap<usize, &'a Scene>;

fn items<'a>(design: &'a Design, plates: &Plates<'a>) -> BTreeMap<&'a str, Item<'a>> {
    let mut result = BTreeMap::new();
    let item = |id: &str, part| Item {
        part,
        cad: design.cad_sources.get(id),
        hash: design.sources.get(id),
        key: design.origin_refs.get(id),
        source: design.source(id),
        colors: design.colors.get(id),
        inlay: design.links.get(id),
    };
    for (&number, scene) in plates {
        for part in &scene.parts {
            result.insert(part.id.as_str(), item(&part.id, Some((number, part))));
        }
    }
    // Some recipes still rely on attribution for a consumed boolean operand.
    for id in design.sources.keys() {
        result.entry(id).or_insert_with(|| item(id, None));
    }
    result
}

fn describe(item: Option<Item<'_>>, d: &Design) -> String {
    let Some(item) = item else {
        return "Deleted".into();
    };
    let mut source = String::new();
    if let Some(src) = item.source {
        for line in [
            &src.file_name,
            &src.author,
            &src.license,
            &src.restrictions,
            &src.retrieved,
        ] {
            if !line.is_empty() {
                source.push('\n');
                source.push_str(line);
            }
        }
        if let Some(scale) = src.scale_mm {
            source.push_str(&format!("\n{scale} mm per unit"));
        }
    }
    if item.cad.is_some() {
        source.push_str("\nCadQuery template");
    }
    if let Some(hash) = item.hash {
        source.push_str(&format!("\nSource {}", hash.get(..8).unwrap_or(hash)));
    }
    let Some((index, part)) = item.part else {
        return format!("Source record only{source}");
    };
    let mut text = format!("{} · Plate {}", part.name, index + 1);
    if let Ok(bounds) = part.bounds() {
        let [w, h, t] = bounds.size();
        let [x, y, z] = bounds.base_center();
        text.push_str(&format!(
            "\n{w:.2} × {h:.2} × {t:.2} mm\nX {x:.2}   Y {y:.2}   Z {z:.2}   ·   {:.1}°",
            part.placement.rotation_deg
        ));
    }
    let materials = item
        .colors
        .map(|p| p.profiles.as_slice())
        .or_else(|| item.inlay.map(|i| i.profile.members.as_slice()))
        .unwrap_or(std::slice::from_ref(&part.material));
    text.push_str(&format!(
        "\n{}",
        materials
            .iter()
            .map(|id| d.profiles.get(id).map_or(id.as_str(), |p| p.name.as_str()))
            .collect::<Vec<_>>()
            .join(" / ")
    ));
    if let Some(colors) = item.colors {
        let cuts = colors
            .offsets_mm
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(", ");
        text.push_str(&format!("\n{:?} cuts at {cuts} mm", colors.axis));
    }
    if let Some(inlay) = item.inlay {
        text.push_str(&format!("\n{}", inlay.label()));
    }
    text.push_str(&source);
    text
}

fn attach(next: &mut Design, id: &str, item: Item<'_>) -> Result<()> {
    if let Some(source) = item.cad {
        next.cad_sources.insert(id.to_owned(), source.clone());
    }
    if let Some(hash) = item.hash {
        next.sources.insert(id.to_owned(), hash.clone());
    }
    if let (Some(key), Some(source)) = (item.key, item.source) {
        // Legacy imports can reuse a byte hash for distinct source records.
        let mut key = key.clone();
        if next.origins.get(&key).is_some_and(|old| old != source) {
            key = layerwork_storage::digest(&serde_json::to_vec(source)?);
        }
        next.origins.insert(key.clone(), source.clone());
        next.origin_refs.insert(id.to_owned(), key);
    }
    if let Some(plan) = item.colors {
        next.colors.insert(id.to_owned(), plan.clone());
    }
    if let Some(inlay) = item.inlay {
        next.links.insert(id.to_owned(), inlay.clone());
    }
    Ok(())
}

struct Resolver<'a> {
    answers: &'a BTreeMap<String, Side>,
    conflicts: Vec<Conflict>,
}

impl Resolver<'_> {
    fn choose<T: PartialEq + Copy>(
        &mut self,
        key: String,
        title: impl Into<String>,
        values: [T; 3],
        describe: impl Fn(T, Side) -> String,
    ) -> T {
        let [base, destination, branch] = values;
        if destination == branch || branch == base {
            return destination;
        }
        if destination == base {
            return branch;
        }
        let choice = self.answers.get(&key).copied();
        self.conflicts.push(Conflict {
            key,
            title: title.into(),
            destination: describe(destination, Side::Destination),
            branch: describe(branch, Side::Branch),
            choice,
        });
        if choice == Some(Side::Branch) {
            branch
        } else {
            destination
        }
    }

    fn whole(&mut self, destination: &Design, branch: &Design, reason: String) -> Design {
        let summary = |d: &Design| {
            format!(
                "Complete project\nPlates {}  ·  Parts {}",
                d.count(),
                d.plates().map(|s| s.parts.len()).sum::<usize>()
            )
        };
        let key = "whole".to_string();
        let choice = self.answers.get(&key).copied();
        self.conflicts.clear();
        self.conflicts.push(Conflict {
            key,
            title: reason,
            destination: summary(destination),
            branch: summary(branch),
            choice,
        });
        if choice == Some(Side::Branch) {
            branch.clone()
        } else {
            destination.clone()
        }
    }

    // A previous merge may have appended an entire branch plate because
    // the destination took its original number. A new part has no prior destination.
    // Let the user decide whether additions belong with the old group or
    // on the same numbered plate. Never infer a move from a single name.
    fn plate_destinations(
        &mut self,
        base: &Design,
        destination: &Design,
        branch: &Design,
    ) -> BTreeMap<usize, usize> {
        let mut changed = BTreeMap::new();
        if destination.count() <= base.count() || branch.count() < base.count() {
            return changed;
        }
        let old_ids: BTreeSet<_> = base
            .plates()
            .flat_map(|p| p.parts.iter().map(|v| &v.id))
            .collect();
        let appended: Vec<_> = destination
            .plates()
            .enumerate()
            .skip(base.count())
            .map(|(i, p)| {
                let ids: BTreeSet<_> = p
                    .parts
                    .iter()
                    .map(|v| &v.id)
                    .filter(|id| old_ids.contains(id))
                    .collect();
                (i, ids)
            })
            .collect();
        for (i, (old, incoming)) in base.plates().zip(branch.plates()).enumerate() {
            if old.parts.is_empty()
                || (old.parts.len() >= incoming.parts.len()
                    && old.printer == incoming.printer
                    && old.spacing_mm == incoming.spacing_mm)
            {
                continue;
            }
            let members = old.parts.iter().map(|p| &p.id).collect::<BTreeSet<_>>();
            let incoming_ids = incoming.parts.iter().map(|p| &p.id).collect();
            if !members.is_subset(&incoming_ids) {
                continue;
            }
            let Some(&(target, _)) = appended.iter().find(|(_, ids)| ids == &members) else {
                continue;
            };
            let chosen_plate = self.choose(
                format!("align-{i}"),
                format!("Destination of additions or settings from plate {}", i + 1),
                [None, Some(i), Some(target)],
                |_, side| match side {
                    Side::Destination => format!("Keep plate number {} on the destination", i + 1),
                    Side::Branch => format!(
                        "Keep the group together on plate {} with {}",
                        target + 1,
                        old.parts[0].name
                    ),
                },
            );
            if chosen_plate == Some(target) {
                changed.insert(i, target);
            }
        }
        changed
    }

    fn combine(&mut self, base: &Design, destination: &Design, branch: &Design) -> Result<Design> {
        // A combined result that exceeds a project limit may have required a
        // whole-project choice after resolving individual conflicts.
        if self.answers.contains_key("whole") {
            return Ok(self.whole(
                destination,
                branch,
                "Choose one complete project to keep.".into(),
            ));
        }
        // Plate numbers are positional. A simultaneous removal and change can
        // renumber the same part twice. Let the user pick the complete project
        // instead of silently assigning material or geometry to the wrong bed.
        let removed = destination.count() < base.count() || branch.count() < base.count();
        let same = |a: &Design, b: &Design| {
            a.plates().eq(b.plates())
                && a.links == b.links
                && a.colors == b.colors
                && a.sources == b.sources
                && a.origins == b.origins
        };
        if removed && !same(destination, branch) && !same(destination, base) && !same(branch, base)
        {
            return Ok(self.whole(
                destination, branch,
                "A plate was removed during another layout change. Choose one complete project to keep.".into(),
            ));
        }
        // Independently added plates remain separate. Keep the destination numbering
        // and append the incoming additions in their original order.
        let destinations = self.plate_destinations(base, destination, branch);
        let shift = if destination.count() > base.count()
            && branch.count() > base.count()
            && (!destinations.is_empty()
                || !destination
                    .plates()
                    .skip(base.count())
                    .eq(branch.plates().skip(base.count())))
        {
            destination.count() - base.count()
        } else {
            0
        };
        let renumber = |i: usize| {
            if i >= base.count() {
                i + shift
            } else {
                destinations.get(&i).copied().unwrap_or(i)
            }
        };
        let layouts: [Plates; 3] = [
            base.plates()
                .enumerate()
                .map(|(i, s)| (renumber(i), s))
                .collect(),
            destination.plates().enumerate().collect(),
            branch
                .plates()
                .enumerate()
                .map(|(i, s)| (renumber(i), s))
                .collect(),
        ];
        let count = if removed {
            destination.count().min(branch.count())
        } else {
            destination.count().max(branch.count() + shift)
        };
        if count > MAX_PLATES {
            return Ok(self.whole(
                destination, branch,
                format!("Together the branches exceed {MAX_PLATES} plates. Choose one complete project."),
            ));
        }
        let mut scenes = Vec::with_capacity(count);
        for i in 0..count {
            let headers = layouts
                .each_ref()
                .map(|map| map.get(&i).map(|s| (s.printer, s.spacing_mm)));
            let (printer, spacing_mm) = self
                .choose(
                    format!("plate-{i}"),
                    format!("Printer and spacing on plate {}", i + 1),
                    headers,
                    |h, _| {
                        h.map_or_else(
                            || "Removed".into(),
                            |(p, g)| format!("{} · {g} mm", crate::workbench::printer_name(&p)),
                        )
                    },
                )
                .context("Missing plate settings")?;
            scenes.push(Scene {
                printer,
                spacing_mm,
                parts: vec![],
            });
        }
        let mut next = Design::new(scenes[0].clone());
        let sides = [base, destination, branch];
        next.concept = self
            .choose(
                "concept".into(),
                "Approved concept",
                sides.map(|d| d.concept.as_ref()),
                |c, _| {
                    c.map_or_else(
                        || "None".into(),
                        |c| format!("{} × {} mm", c.width, c.depth),
                    )
                },
            )
            .cloned();
        // A checkpoint includes setups for all printers, including the one
        // currently used only as a handoff override. Merge independent fields.
        for printer in Printer::ALL {
            let name = crate::workbench::printer_name(&printer);
            // A physical machine and its hardware must merge as a unit.
            if sides.iter().any(|d| d.instances.contains_key(&printer)) {
                let (instance, hardware) = self.choose(
                    format!("printer-instance-{name}"),
                    format!("{name} printer"),
                    sides.map(|d| (d.instances.get(&printer), d.hardware.get(printer))),
                    |(m, h), _| {
                        format!(
                            "{} · {} mm · {}",
                            m.map_or("Model defaults", |i| &i.name),
                            h.nozzle.mm(),
                            h.surface.label()
                        )
                    },
                );
                if let Some(m) = instance {
                    next.instances.insert(printer, m.clone());
                }
                *next.hardware.get_mut(printer) = hardware;
                continue;
            }
            let setups = sides.map(|d| d.hardware.get(printer));
            let target = next.hardware.get_mut(printer);
            target.nozzle = self.choose(
                format!("nozzle-{name}"),
                format!("{name} nozzle"),
                setups.map(|h| h.nozzle),
                |nozzle, _| format!("{} mm", nozzle.mm()),
            );
            target.surface = self.choose(
                format!("surface-{name}"),
                format!("{name} build plate"),
                setups.map(|h| h.surface),
                |plate, _| plate.label().into(),
            );
        }
        next.wall_speed = self.choose(
            "wall-speed".into(),
            "Outer wall speed",
            sides.map(|d| d.wall_speed),
            |s, _| format!("{s} mm/s"),
        );
        next.process = self
            .choose(
                "process".into(),
                "Print process",
                sides.map(|d| d.process.as_ref()),
                |p, _| p.map_or_else(|| "Default".into(), |p| {
                    let s = &p.settings;
                    let toggle = |v| if v { "on" } else { "off" };
                    format!("{} · {}\n{} mm layers · {} mm brim\nOuter {} · Inner {} · First {} mm/s\nSupports {} · Prime tower {}",
                        p.name, p.surface, s.layer_height_mm, s.brim_mm, p.outer_mm_s, s.inner_wall_mm_s,
                        s.first_layer_mm_s, toggle(s.support), toggle(s.prime_tower))
                }),
            )
            .cloned();
        next.clearance = self
            .choose(
                "clearance".into(),
                "Plate clearance",
                sides.map(|d| &d.clearance),
                |c, _| {
                    format!(
                        "{} mm brim · {} reserved areas",
                        c.brim_mm,
                        c.reserved.len()
                    )
                },
            )
            .clone();
        next.profiles.clear();
        for id in sides
            .iter()
            .flat_map(|d| d.profiles.keys())
            .collect::<BTreeSet<_>>()
        {
            if let Some(profile) = self.choose(
                format!("filament-{id}"),
                "Filament profile",
                sides.map(|d| d.profiles.get(id)),
                |p, _| {
                    p.map_or_else(
                        || "Removed".into(),
                        |p| {
                            format!(
                                "{} · {} · {}\nNozzle {} °C · Bed {} °C",
                                p.name, p.family, p.color, p.nozzle_c, p.bed_c
                            )
                        },
                    )
                },
            ) {
                next.profiles.insert(id.clone(), profile.clone());
            }
        }
        let entries = std::array::from_fn::<_, 3, _>(|i| items(sides[i], &layouts[i]));
        let mut chosen = BTreeMap::new();
        for id in entries
            .iter()
            .flat_map(|e| e.keys().copied())
            .collect::<BTreeSet<_>>()
        {
            let mut variants = entries.each_ref().map(|m| m.get(id).copied());
            let title = variants
                .iter()
                .flatten()
                .find_map(|v| v.part.map(|(_, p)| p.name.as_str()))
                .unwrap_or("Imported source");
            // A prior merge can have appended this plate to a different
            // position on the destination. Keep that destination when the branch later
            // changes the part itself. Deletion still conflicts with a move.
            if let [Some(old), Some(left), Some(right)] =
                variants.map(|v| v.and_then(|item| item.part.map(|(i, _)| i)))
            {
                let number = self.choose(
                    format!("destination-{id}"),
                    format!("Plate for {title}"),
                    [old, left, right],
                    |i, _| format!("Plate {}", i + 1),
                );
                for variant in variants.iter_mut().flatten() {
                    if let Some((plate, _)) = &mut variant.part {
                        *plate = number;
                    }
                }
            }
            let value = self.choose(format!("part-{id}"), title, variants, |item, side| {
                describe(
                    item,
                    if side == Side::Destination {
                        destination
                    } else {
                        branch
                    },
                )
            });
            if let Some(item) = value {
                attach(&mut next, id, item)?;
                if let Some((number, part)) = item.part {
                    chosen.insert(id, (number, part));
                }
            }
        }
        for (index, scene) in scenes.iter_mut().enumerate() {
            let parts = layouts
                .each_ref()
                .map(|map| map.get(&index).map_or(&[][..], |s| s.parts.as_slice()));
            let [before, left, right] = parts;
            let unchanged = before.iter().map(|p| &p.id).eq(left.iter().map(|p| &p.id));
            let order = if unchanged {
                [right, left]
            } else {
                [left, right]
            };
            // Retaining a part that one branch deleted must also restore its
            // position in the list. Insert missing items before the next
            // surviving neighbor, preserving the order of both sets of adds.
            let on_plate = |p: &&Part| chosen.get(p.id.as_str()).is_some_and(|(i, _)| *i == index);
            let mut ids = order[0]
                .iter()
                .filter(on_plate)
                .map(|p| p.id.as_str())
                .collect::<Vec<_>>();
            let mut at = ids.len();
            for p in order[1].iter().filter(on_plate).rev() {
                if let Some(i) = ids.iter().position(|&id| id == p.id) {
                    at = i;
                } else {
                    ids.insert(at, &p.id);
                }
            }
            for id in ids {
                let (_, selected) = chosen.remove(id).context("Missing merged part")?;
                scene.parts.push(selected.clone());
            }
        }
        ensure!(chosen.is_empty(), "A merged part has no destination plate");
        next.active = if destination.active == base.active {
            renumber(branch.active)
        } else {
            destination.active
        }
        .min(count - 1);
        next.scene = scenes.remove(next.active);
        next.other_plates = scenes;
        if self.conflicts.iter().all(|c| c.choice.is_some()) {
            if let Err(error) = next.validate() {
                return Ok(self.whole(
                    destination,
                    branch,
                    format!(
                        "These changes cannot be combined. {error} Choose one complete project."
                    ),
                ));
            }
        }
        Ok(next)
    }
}
