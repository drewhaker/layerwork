//! Color variants keep fully resolved, immutable print settings. A saved
//! parent snapshot permits later edits without reading another project or
//! changing the interpretation of an existing checkpoint.
use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, Hash, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
pub enum Field {
    Nozzle,
    Bed,
    FirstNozzle,
    FirstBed,
    Speed,
    Wall,
    Flow,
    Volume,
    Cooling,
    K,
}

impl Field {
    pub const ALL: [Self; 10] = [
        Self::Nozzle,
        Self::Bed,
        Self::FirstNozzle,
        Self::FirstBed,
        Self::Speed,
        Self::Wall,
        Self::Flow,
        Self::Volume,
        Self::Cooling,
        Self::K,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Nozzle => "Nozzle",
            Self::Bed => "Bed",
            Self::FirstNozzle => "First layer nozzle",
            Self::FirstBed => "First layer bed",
            Self::Speed => "Print speed",
            Self::Wall => "Outer wall limit",
            Self::Flow => "Flow ratio",
            Self::Volume => "Max flow",
            Self::Cooling => "Cooling",
            Self::K => "Measured K",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Print {
    pub nozzle: u16,
    pub bed: u16,
    pub speed: Option<Range>,
    pub wall: Option<f64>,
    pub tuning: FilamentSettings,
}

impl Print {
    pub fn from_color(f: &Filament) -> Self {
        let p = f.properties();
        Self {
            nozzle: f.nozzle_c,
            bed: f.bed_c,
            speed: p.claims.speed,
            wall: p.wall_limit_mm_s,
            tuning: p.tuning,
        }
    }

    pub fn copy_field(&mut self, source: &Self, field: Field) {
        match field {
            Field::Nozzle => self.nozzle = source.nozzle,
            Field::Bed => self.bed = source.bed,
            Field::FirstNozzle => self.tuning.first_nozzle_c = source.tuning.first_nozzle_c,
            Field::FirstBed => self.tuning.first_bed_c = source.tuning.first_bed_c,
            Field::Speed => self.speed = source.speed,
            Field::Wall => self.wall = source.wall,
            Field::Flow => self.tuning.flow_ratio = source.tuning.flow_ratio,
            Field::Volume => self.tuning.max_volumetric_mm3_s = source.tuning.max_volumetric_mm3_s,
            Field::Cooling => self.tuning.cooling_percent = source.tuning.cooling_percent,
            Field::K => self.tuning.measured_k = source.tuning.measured_k,
        }
    }

    pub fn changed(&self, source: &Self) -> BTreeSet<Field> {
        Field::ALL
            .into_iter()
            .filter(|&field| {
                let mut copy = self.clone();
                copy.copy_field(source, field);
                copy != *self
            })
            .collect()
    }

    pub fn display(&self, field: Field) -> String {
        match field {
            Field::Nozzle => format!("{} °C", self.nozzle),
            Field::Bed => format!("{} °C", self.bed),
            Field::FirstNozzle => format!("{} °C", self.tuning.first_nozzle_c),
            Field::FirstBed => format!("{} °C", self.tuning.first_bed_c),
            Field::Speed => self
                .speed
                .map_or_else(|| "Unset".into(), |r| format!("{}–{} mm/s", r.min, r.max)),
            Field::Wall => self
                .wall
                .map_or_else(|| "Unset".into(), |n| format!("{n} mm/s")),
            Field::Flow => self.tuning.flow_ratio.to_string(),
            Field::Volume => format!("{} mm³/s", self.tuning.max_volumetric_mm3_s),
            Field::Cooling => format!("{}%", self.tuning.cooling_percent),
            Field::K => self
                .tuning
                .measured_k
                .map_or_else(|| "Unset".into(), |n| n.to_string()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Inheritance {
    pub defaults: Print,
    pub custom: BTreeSet<Field>,
}

pub fn material(f: &Filament) -> &str {
    f.settings
        .as_ref()
        .map(|s| s.claims.material.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(&f.family)
}

pub fn manufacturer(f: &Filament) -> String {
    let props = f.properties();
    let claims = &props.claims;
    let brand = claims.manufacturer.trim();
    let line = claims.line.trim();
    if brand.is_empty() {
        "Independent profile".to_owned()
    } else {
        format!(
            "{} {}",
            brand,
            if line.is_empty() { material(f) } else { line }
        )
    }
}

fn same_group(a: &Filament, b: &Filament) -> bool {
    let (Some(a_props), Some(b_props)) = (&a.settings, &b.settings) else {
        return a.id == b.id;
    };
    let ac = &a_props.claims;
    let bc = &b_props.claims;
    (a.id == b.id || !ac.manufacturer.trim().is_empty())
        && a.family.eq_ignore_ascii_case(&b.family)
        && material(a).eq_ignore_ascii_case(material(b))
        && ac
            .manufacturer
            .trim()
            .eq_ignore_ascii_case(bc.manufacturer.trim())
        && ac.line.trim().eq_ignore_ascii_case(bc.line.trim())
}

pub struct Group<'a> {
    pub colors: Vec<&'a Filament>,
    pub defaults: Print,
}

impl<'a> Group<'a> {
    /// Import old records without rewriting any revision. The oldest active
    /// color seeds a named group. A mismatch is always a custom setting.
    pub fn load(selected: &Filament, current: impl Iterator<Item = &'a Filament>) -> Self {
        let colors: Vec<_> = current.filter(|f| same_group(selected, f)).collect();
        let defaults = colors
            .iter()
            .find_map(|f| {
                f.settings
                    .as_ref()?
                    .inheritance
                    .as_ref()
                    .map(|s| s.defaults.clone())
            })
            .unwrap_or_else(|| Print::from_color(colors.last().copied().unwrap_or(selected)));
        Self { colors, defaults }
    }

    pub fn resolve(&self, f: &Filament) -> Inheritance {
        let mut custom = f
            .settings
            .as_ref()
            .and_then(|s| s.inheritance.as_ref())
            .map(|s| s.custom.clone())
            .unwrap_or_default();
        custom.extend(Print::from_color(f).changed(&self.defaults));
        Inheritance {
            defaults: self.defaults.clone(),
            custom,
        }
    }

    pub fn revise(
        &self,
        f: &Filament,
        parent: &Print,
        values: &Print,
        custom: BTreeSet<Field>,
    ) -> Filament {
        let mut next = f.clone();
        let mut resolved = parent.clone();
        for field in &custom {
            resolved.copy_field(values, *field);
        }
        let mut p = f.properties();
        p.tuning = resolved.tuning;
        p.wall_limit_mm_s = resolved.wall;
        p.claims.speed = resolved.speed;
        p.inheritance = Some(Box::new(Inheritance {
            defaults: parent.clone(),
            custom,
        }));
        next.nozzle_c = resolved.nozzle;
        next.bed_c = resolved.bed;
        next.settings = Some(p);
        next
    }
}

impl MaterialStore<'_> {
    pub fn save_colors(
        &self,
        expected: &BTreeSet<String>,
        edits: Vec<Filament>,
        selected: &str,
    ) -> Result<String> {
        let mut focus = selected.to_owned();
        let mut rows = vec![];
        for mut f in edits {
            f.check().with_context(|| format!("Check {}", f.name))?;
            let previous = std::mem::replace(&mut f.id, Uuid::new_v4().to_string());
            if previous == selected {
                focus = f.id.clone();
            }
            rows.push((previous, f.id.clone(), serde_json::to_vec(&f)?));
        }
        self.lib.revise_colors(expected, &rows)?;
        Ok(focus)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colors::Shelf;
    fn colors(lib: &Library) -> Result<Vec<Filament>> {
        let rows = lib.profile_records()?;
        let heads = Shelf::from_library(lib, &rows)?.eligible;
        rows.iter()
            .filter(|row| heads.contains(&row.id))
            .map(|row| Ok(serde_json::from_slice(&row.profile)?))
            .collect()
    }

    #[test]
    fn migration_keeps_teal_custom_and_rejects_stale_parent_edits() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut bench = Bench::create(&dir.path().join("design"), true, dir.path())?;
        let mut ids = vec![];
        for (name, temp, hex) in [
            ("White", 220, "#FFFFFF"),
            ("Black", 220, "#000000"),
            ("Teal", 215, "#188080"),
        ] {
            let mut f = Filament {
                name: name.into(),
                color: hex.into(),
                nozzle_c: temp,
                ..Default::default()
            };
            let mut p = f.properties();
            p.claims.manufacturer = "Insignia".to_owned();
            p.claims.material = "PLA+".to_owned();
            p.claims.color = name.to_owned();
            f.settings = Some(p);
            ids.push(bench.save_profile(f)?);
        }
        bench.pins()?;
        bench.assign(0, &ids[0])?;
        bench.commit("Pinned white")?;
        let pinned = bench.project.scene("HEAD")?;
        let store = bench.materials();
        let before = colors(store.lib)?;
        let group = Group::load(&before[0], before.iter());
        assert_eq!(group.colors.len(), 3);
        assert_eq!(group.defaults.nozzle, 220);
        let mut defaults = group.defaults.clone();
        defaults.nozzle = 225;
        let edits: Vec<_> = group
            .colors
            .iter()
            .map(|f| group.revise(f, &defaults, &Print::from_color(f), group.resolve(f).custom))
            .collect();
        let expected = ids.into_iter().collect();
        store.save_colors(&expected, edits.clone(), &before[0].id)?;
        assert!(store.save_colors(&expected, edits, &before[0].id).is_err());
        let after = colors(store.lib)?;
        assert_eq!(after.len(), 3);
        let teal = after.iter().find(|f| f.name == "Teal").unwrap();
        let group = Group::load(teal, after.iter());
        for color in &after {
            assert_eq!(color.nozzle_c, if color.name == "Teal" { 215 } else { 225 });
        }
        assert_eq!(bench.project.scene("HEAD")?, pinned);
        let mut custom = group.resolve(teal).custom;
        assert!(custom.remove(&Field::Nozzle));
        let reset = group.revise(teal, &group.defaults, &Print::from_color(teal), custom);
        assert_eq!(reset.nozzle_c, 225);
        Ok(())
    }
}
