//! Chat proposes a single print setting. Scope, affected colors and values
//! are resolved from local records. Only the inline Apply action calls save.
use super::*;
use crate::{
    colors::Shelf,
    materials::inheritance::{manufacturer, Field, Group, Print},
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Create {
        name: String,
        family: String,
        hex: String,
        nozzle_c: u16,
        bed_c: u16,
    },
    Color {
        profile_id: String,
        field: Field,
        value: f64,
    },
    Parent {
        profile_id: String,
        field: Field,
        value: f64,
    },
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Proposal {
    pub change: Change,
    pub source_url: Option<String>,
    #[serde(skip)]
    colors: Vec<Filament>,
    #[serde(skip)]
    selected: String,
    #[serde(skip)]
    pub refreshed: bool,
    #[serde(skip)]
    pub editing: bool,
}

pub struct Comparison {
    pub scope: String,
    pub setting: String,
    pub affected: Vec<String>,
    pub exceptions: Vec<String>,
    edits: Vec<Filament>,
}

fn alter(p: &mut Print, field: Field, value: f64) -> Result<()> {
    ensure!(
        value.is_finite() && value >= 0.,
        "Enter a non-negative value"
    );
    if matches!(
        field,
        Field::Nozzle | Field::Bed | Field::FirstNozzle | Field::FirstBed | Field::Cooling
    ) {
        ensure!(
            value.fract() == 0. && value <= 300.,
            "Enter a whole number in the supported range"
        );
    }
    match field {
        Field::Nozzle => p.nozzle = value as u16,
        Field::Bed => p.bed = value as u16,
        Field::FirstNozzle => p.tuning.first_nozzle_c = value as u16,
        Field::FirstBed => p.tuning.first_bed_c = value as u16,
        Field::Flow => p.tuning.flow_ratio = value,
        Field::Volume => p.tuning.max_volumetric_mm3_s = value,
        Field::Cooling => {
            ensure!(value <= 100., "Cooling cannot exceed 100%");
            p.tuning.cooling_percent = value as u8
        }
        Field::K => p.tuning.measured_k = Some(value),
        Field::Wall => p.wall = Some(value),
        Field::Speed => bail!("Edit the full speed range in the filament library"),
    }
    Ok(())
}

impl Proposal {
    pub(super) fn prepare(&mut self, b: &Bench, shared: &[SharedColor]) -> Result<()> {
        if let Some(source) = &self.source_url {
            bounded(source, 512)?;
            ensure!(
                source.starts_with("https://") && !source.contains(char::is_whitespace),
                "Cite a public HTTPS source"
            );
        }
        if let Change::Color { profile_id, .. } | Change::Parent { profile_id, .. } = &self.change {
            ensure!(
                shared.iter().any(|s| s.profile_id == *profile_id),
                "Choose a shared color from this request"
            );
            let original = profile_id.clone();
            self.selected = original.clone();
            self.reload(b)?;
            self.refreshed = self.selected != original;
        }
        self.comparison()?;
        Ok(())
    }

    fn reload(&mut self, b: &Bench) -> Result<()> {
        let records = b.materials().lib.profile_records()?;
        let eligible = Shelf::from_library(&b.materials().lib, &records)?.eligible;
        let identity = &records
            .iter()
            .find(|p| p.id == self.selected)
            .context("The selected revision is gone")?
            .filament_id;
        self.selected = records
            .iter()
            .find(|p| p.filament_id == *identity && eligible.contains(&p.id))
            .context("This color is no longer available. Request a different color.")?
            .id
            .clone();
        self.colors = records
            .iter()
            .filter(|p| eligible.contains(&p.id))
            .map(|row| Ok(serde_json::from_slice(&row.profile)?))
            .collect::<Result<_>>()?;
        Ok(())
    }
    fn expected(&self) -> BTreeSet<String> {
        self.colors.iter().map(|f| f.id.clone()).collect()
    }

    pub fn comparison(&self) -> Result<Comparison> {
        let (field, value, parent) = match &self.change {
            Change::Create {
                name,
                family,
                hex,
                nozzle_c,
                bed_c,
            } => {
                bounded(name, 96)?;
                bounded(family, 32)?;
                let next = Filament {
                    name: name.clone(),
                    family: family.clone(),
                    color: hex.clone(),
                    nozzle_c: *nozzle_c,
                    bed_c: *bed_c,
                    ..Default::default()
                };
                next.check()?;
                return Ok(Comparison{
                    scope:format!("New independent profile · {family} · {hex}"),
                    setting:format!("New → Nozzle {nozzle_c} °C · Bed {bed_c} °C (also first layer). Other settings use library defaults."),
                    affected:vec![name.clone()],exceptions:vec![],edits:vec![next],
                });
            }
            Change::Color { field, value, .. } => (*field, *value, false),
            Change::Parent { field, value, .. } => (*field, *value, true),
        };
        let selected = self
            .colors
            .iter()
            .find(|f| f.id == self.selected)
            .context("Select an active color")?;
        let group = Group::load(selected, self.colors.iter());
        let mut print = if parent {
            group.defaults.clone()
        } else {
            Print::from_color(selected)
        };
        let before = print.display(field);
        alter(&mut print, field, value)?;
        let mut result = Comparison {
            scope: if parent {
                format!("Shared parent · {}", manufacturer(selected))
            } else {
                format!(
                    "Only {} · {} → custom override",
                    selected.name,
                    if group.resolve(selected).custom.contains(&field) {
                        "Custom"
                    } else {
                        "Inherited"
                    }
                )
            },
            setting: format!("{}   {} → {}", field.label(), before, print.display(field)),
            affected: vec![],
            exceptions: vec![],
            edits: vec![],
        };
        for color in &group.colors {
            let mut custom = group.resolve(color).custom;
            let next = if parent {
                let current = Print::from_color(color);
                if custom.contains(&field) {
                    result
                        .exceptions
                        .push(format!("{} ({})", color.name, current.display(field)));
                } else {
                    result.affected.push(color.name.clone());
                }
                group.revise(color, &print, &current, custom)
            } else if color.id == self.selected {
                result.affected.push(color.name.clone());
                custom.insert(field);
                group.revise(color, &group.defaults, &print, custom)
            } else {
                continue;
            };
            next.check()
                .with_context(|| format!("Check {}", next.name))?;
            result.edits.push(next);
        }
        Ok(result)
    }

    fn save(&mut self, b: &Bench) -> Result<bool> {
        let plan = self.comparison()?;
        if matches!(self.change, Change::Create { .. }) {
            b.save_profile(plan.edits.into_iter().next().context("Missing profile")?)?;
            return Ok(true);
        }
        let expected = self.expected();
        // The writer checks all active revisions under the SQLite lock.
        // If anything changed, replace the card and require another click.
        if let Err(error) = b
            .materials()
            .save_colors(&expected, plan.edits, &self.selected)
        {
            self.reload(b)?;
            if self.expected() == expected {
                return Err(error);
            }
            self.refreshed = true;
            self.editing = false;
            return Ok(false);
        }
        Ok(true)
    }
}

impl Pending {
    pub fn profile_mut(&mut self) -> Option<&mut Proposal> {
        match &mut self.op {
            Operation::Filament(p) => Some(p),
            _ => None,
        }
    }
    pub fn is_profile(&self) -> bool {
        matches!(self.op, Operation::Filament(_))
    }
    pub fn apply_profile(&mut self, b: &mut Bench) -> Result<bool> {
        ensure!(
            self.pinned.is_none() && self.base.matches_view(&b.base()?, &b.design)?,
            "The project changed. Request a fresh proposal."
        );
        let saved = self
            .profile_mut()
            .context("Review a filament proposal first")?
            .save(b)?;
        if saved {
            b.edits.invalidate_requests();
        }
        Ok(saved)
    }
}
