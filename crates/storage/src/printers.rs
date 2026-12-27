//! Versioned nominal build surfaces and the user's last reviewed slot bindings.
//! Plate geometry is in millimeters from the lower-left corner. Unchecked
//! exclusions must never be reported as a verified empty exclusion list.
use crate::{canonical, Library};
use anyhow::{ensure, Context, Result};
use layerwork_domain::{BuildSurface, Hardware, Nozzle, Printer};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

// Snapshots from the first two supported machines are embedded in receipts.
// Keep their identifiers, source strings and unchecked exclusion state stable.
const ORIGINAL_PRINTERS: [Printer; 2] = [Printer::A1, Printer::A1Mini];
const PROFILE_SOURCE: &str =
    "Bambu Studio BBL machine profiles · 9d78c04efd9d0bb9354c1b7ee547a291c5d9f50e";
type Point = [f64; 2];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterRevision {
    pub printer_id: String,
    pub revision_id: String,
    pub bed_polygon_mm: Vec<Point>,
    pub keep_out_polygons_mm: Vec<Vec<Point>>,
    pub keep_outs_checked: bool,
    pub origin: String,
    pub usable_z_mm: f64,
    pub nozzle_mm: f64,
    pub surface: String,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrinterRecord {
    pub snapshot: PrinterRevision,
    pub created_at: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotAssignment {
    /// None represents the external spool. The single supported AMS unit has four slots.
    pub slot: Option<u8>,
    pub profile_revision_id: String,
    pub color: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlotConfirmation {
    pub printer_id: String,
    pub printer_revision_id: String,
    pub confirmed_at: String,
    pub slots: Vec<SlotAssignment>,
}

fn rectangle([x, y]: Point) -> Vec<Point> {
    vec![[0., 0.], [x, 0.], [x, y], [0., y]]
}

fn nominal_id(printer: Printer) -> String {
    let model = printer.studio_name().to_ascii_lowercase().replace(' ', "-");
    format!("{model}-04-textured-pei-v1")
}

impl PrinterRevision {
    pub fn nominal(printer_id: &str) -> Result<Self> {
        let printer =
            Printer::from_studio_name(printer_id).context("Choose a supported printer")?;
        Ok(Self::for_printer(printer))
    }

    fn for_printer(printer: Printer) -> Self {
        let corner = printer.excluded_corner_mm();
        Self {
            printer_id: printer.studio_name().into(),
            revision_id: nominal_id(printer),
            bed_polygon_mm: rectangle(printer.bed_mm()),
            keep_out_polygons_mm: corner.map(rectangle).into_iter().collect(),
            keep_outs_checked: corner.is_some(),
            origin: "lower-left".into(),
            usable_z_mm: printer.volume_mm()[2],
            nozzle_mm: Nozzle::Mm04.mm(),
            surface: BuildSurface::Textured.into(),
            source: if ORIGINAL_PRINTERS.contains(&printer) {
                "Layerwork design v1.0 p. 8 · nominal envelope · Bambu Studio 02.09.02.65"
            } else if printer.brand() == layerwork_domain::Brand::Prusa {
                "PrusaSlicer 2.9.8 · PrusaResearch.ini"
            } else {
                PROFILE_SOURCE
            }
            .into(),
        }
    }

    /// Old receipts must resolve to exactly the original nominal revision.
    /// Additional combinations are saved only when first used.
    pub fn configured(printer_id: &str, hardware: Hardware) -> Result<Self> {
        let printer =
            Printer::from_studio_name(printer_id).context("Choose a supported printer")?;
        let mut snapshot = Self::for_printer(printer);
        if !hardware.is_default() {
            snapshot.nozzle_mm = hardware.nozzle.mm();
            snapshot.surface = hardware.surface.into();
            snapshot.revision_id = format!(
                "{}-{}-{}-v2",
                printer_id, snapshot.nozzle_mm, snapshot.surface
            )
            .to_ascii_lowercase()
            .replace(' ', "-");
            if ORIGINAL_PRINTERS.contains(&printer) {
                snapshot.source =
                    "Layerwork printer defaults v2 · Bambu Studio BBL machine profiles".into();
            }
            snapshot.validate()?;
        }
        Ok(snapshot)
    }

    pub fn validate(&self) -> Result<()> {
        let printer =
            Printer::from_studio_name(&self.printer_id).context("Choose a supported printer")?;
        let nominal = Self::for_printer(printer);
        ensure!(
            self.bed_polygon_mm == nominal.bed_polygon_mm
                && self.origin == nominal.origin
                && self.usable_z_mm == nominal.usable_z_mm,
            "Use the nominal bed and lower-left origin"
        );
        let nozzle = Nozzle::try_from(self.nozzle_mm).map_err(anyhow::Error::msg)?;
        ensure!(
            printer.supports_nozzle(nozzle),
            "Unsupported nozzle for {}",
            self.printer_id
        );
        let surface = BuildSurface::try_from(self.surface.clone()).map_err(anyhow::Error::msg)?;
        ensure!(
            surface.supports(printer),
            "{} does not support {}",
            self.printer_id,
            surface.label()
        );
        ensure!(
            !self.revision_id.is_empty()
                && self.revision_id.len() <= 128
                && self
                    .revision_id
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')),
            "Use a printable printer revision identifier"
        );
        ensure!(
            !self.source.trim().is_empty()
                && self.source.len() <= 512
                && !self.source.chars().any(char::is_control),
            "Include a short versioned source for the printer settings"
        );
        ensure!(
            self.keep_out_polygons_mm.len() <= 64
                && (self.keep_outs_checked || self.keep_out_polygons_mm.is_empty()),
            "Review keep-out areas before saving"
        );
        // Local fixtures can add exclusions, but cannot drop the machine's
        // own keep-out from a configured or custom snapshot.
        ensure!(
            nominal
                .keep_out_polygons_mm
                .iter()
                .all(|corner| self.keep_out_polygons_mm.contains(corner)),
            "Preserve the printer's excluded corner"
        );
        for polygon in &self.keep_out_polygons_mm {
            ensure!(
                valid_polygon(polygon, printer.bed_mm()),
                "Invalid keep-out polygon on {}",
                self.printer_id
            );
        }
        if self != &nominal {
            ensure!(
                !Printer::ALL
                    .into_iter()
                    .any(|model| self.revision_id == nominal_id(model)),
                "Use a new ID for revised printer settings"
            );
        }
        Ok(())
    }
}

// A keep-out must be a simple nondegenerate polygon on this bed.
// The closing edge is implicit. Nonadjacent edges must not cross or touch.
fn valid_polygon(points: &[Point], [width, depth]: Point) -> bool {
    fn orient(a: Point, b: Point, c: Point) -> f64 {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    }
    let n = points.len();
    if !(3..=64).contains(&n)
        || points
            .iter()
            .any(|[x, y]| !(0.0..=width).contains(x) || !(0.0..=depth).contains(y))
    {
        return false;
    }
    let mut area = 0.;
    for i in 0..n {
        let (a, b) = (points[i], points[(i + 1) % n]);
        if a == b {
            return false;
        }
        area += a[0] * b[1] - a[1] * b[0];
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % n]);
            let overlap = (0..2)
                .all(|k| a[k].min(b[k]) <= c[k].max(d[k]) && c[k].min(d[k]) <= a[k].max(b[k]));
            if overlap
                && orient(a, b, c) * orient(a, b, d) <= 0.
                && orient(c, d, a) * orient(c, d, b) <= 0.
            {
                return false;
            }
        }
    }
    area.abs() > 1e-9
}

fn timestamp(db: &Connection) -> Result<String> {
    Ok(
        db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%fZ','now')", [], |r| {
            r.get(0)
        })?,
    )
}

fn insert_printer(db: &Connection, p: &PrinterRevision, time: &str) -> Result<()> {
    p.validate()?;
    db.execute(
        "INSERT INTO printer_revision(printer_id,revision_id,profile,created_at) VALUES(?,?,?,?)",
        params![p.printer_id, p.revision_id, serde_json::to_string(p)?, time],
    )?;
    Ok(())
}

pub(super) fn seed(db: &Connection, records: Option<&[PrinterRecord]>) -> Result<()> {
    if let Some(records) = records {
        for record in records {
            insert_printer(db, &record.snapshot, &record.created_at)?;
        }
        // Format 4 backups made before schema 8 contain only the original
        // two machines. Expand those after validating the original registry.
        // A newer backup must contain the entire catalog, so a missing
        // nominal record cannot silently acquire a replacement timestamp.
        let legacy = records.iter().all(|record| {
            ORIGINAL_PRINTERS
                .iter()
                .any(|p| p.studio_name() == record.snapshot.printer_id)
        });
        // Format 4 also predates the Prusa catalog. A backup with any
        // Prusa entry must carry all nine nominal snapshots.
        let has_prusa = records.iter().any(|r| {
            Printer::from_studio_name(&r.snapshot.printer_id)
                .is_some_and(|p| p.brand() == layerwork_domain::Brand::Prusa)
        });
        let required = if legacy {
            ORIGINAL_PRINTERS.as_slice()
        } else {
            Printer::ALL.as_slice()
        };
        for &model in required {
            if !has_prusa && model.brand() == layerwork_domain::Brand::Prusa {
                continue;
            }
            ensure!(
                fetch_printer(db, &nominal_id(model))?.is_some(),
                "Missing nominal printer revision for {}",
                model.studio_name()
            );
        }
        return Ok(());
    }
    let now = timestamp(db)?;
    for model in ORIGINAL_PRINTERS {
        insert_printer(db, &PrinterRevision::for_printer(model), &now)?;
    }
    Ok(())
}

/// Catalog migrations are additive. A migrated library can already contain immutable
/// presets, including old receipts and restored confirmations, with their
/// original IDs and timestamps. Never replace or infer any of those.
pub(super) fn extend_catalog(db: &Connection) -> Result<()> {
    let now = timestamp(db)?;
    for printer in Printer::ALL {
        let nominal = PrinterRevision::for_printer(printer);
        if fetch_printer(db, &nominal.revision_id)?.is_none() {
            insert_printer(db, &nominal, &now)?;
        }
    }
    Ok(())
}

fn fetch_printer(db: &Connection, id: &str) -> Result<Option<PrinterRecord>> {
    let row: Option<(String, String)> = db
        .query_row(
            "SELECT profile,created_at FROM printer_revision WHERE revision_id=?",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(json, created_at)| {
        let snapshot: PrinterRevision = serde_json::from_str(&json)?;
        snapshot.validate()?;
        Ok(PrinterRecord {
            snapshot,
            created_at,
        })
    })
    .transpose()
}

impl SlotConfirmation {
    fn plan(&self, db: &Connection) -> Result<Vec<u8>> {
        ensure!(
            (1..=4).contains(&self.slots.len()),
            "Choose one to four materials"
        );
        let mut indices = BTreeSet::new();
        let mut plan = BTreeMap::new();
        for binding in &self.slots {
            let id = &binding.profile_revision_id;
            ensure!(
                !id.trim().is_empty() && plan.insert(id, binding.slot).is_none(),
                "Each material must have exactly one assignment"
            );
            match binding.slot {
                Some(index) => ensure!(
                    (1..=4).contains(&index) && indices.insert(index),
                    "Choose distinct AMS slots from 1 to 4"
                ),
                None => ensure!(
                    self.slots.len() == 1,
                    "External spool requires a single material"
                ),
            }
            let color = &binding.color;
            ensure!(
                color.len() == 7
                    && color.starts_with('#')
                    && color.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit),
                "Use #RRGGBB for each slot color"
            );
            let bytes: Vec<u8> = db
                .query_row(
                    "SELECT profile FROM profile_revision WHERE revision_id=?",
                    [id],
                    |r| r.get(0),
                )
                .context("Choose a saved material revision for each assignment")?;
            let profile: serde_json::Value = serde_json::from_slice(&bytes)?;
            if let Some(stored) = profile.get("color") {
                ensure!(
                    stored
                        .as_str()
                        .is_some_and(|s| s.eq_ignore_ascii_case(color)),
                    "The selected slot color differs from its material revision"
                );
            }
        }
        canonical(&serde_json::to_vec(&plan)?)
    }

    pub(super) fn insert(&self, db: &Connection) -> Result<()> {
        let plan = self.plan(db)?;
        db.execute("INSERT INTO slot_plan(printer_id,plan,confirmed_at,printer_revision_id) VALUES(?,?,?,?)",
            params![self.printer_id,plan,self.confirmed_at,self.printer_revision_id])?;
        for s in &self.slots {
            db.execute("INSERT INTO slot_assignment(printer_id,printer_revision_id,slot,profile_revision_id,color,confirmed_at)
                VALUES(?,?,?,?,?,?)",params![self.printer_id,self.printer_revision_id,s.slot.unwrap_or(0),s.profile_revision_id,s.color,self.confirmed_at])?;
        }
        Ok(())
    }
}

impl Library {
    pub fn save_printer_revision(&self, snapshot: &PrinterRevision) -> Result<PrinterRecord> {
        let tx =
            rusqlite::Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let record = if let Some(record) = fetch_printer(&tx, &snapshot.revision_id)? {
            ensure!(
                &record.snapshot == snapshot,
                "Printer revision already exists with different settings"
            );
            record
        } else {
            let created_at = timestamp(&tx)?;
            insert_printer(&tx, snapshot, &created_at)?;
            PrinterRecord {
                snapshot: snapshot.clone(),
                created_at,
            }
        };
        tx.commit()?;
        Ok(record)
    }

    pub fn printer_revision(&self, revision_id: &str) -> Result<PrinterRecord> {
        fetch_printer(&self.connection, revision_id)?.context("Unknown printer revision")
    }

    pub fn printer_revisions(&self) -> Result<Vec<PrinterRecord>> {
        let mut stmt = self
            .connection
            .prepare("SELECT revision_id FROM printer_revision ORDER BY revision_id")?;
        let ids = stmt.query_map([], |r| r.get::<_, String>(0))?;
        ids.map(|id| self.printer_revision(&id?)).collect()
    }

    /// Forget just this machine's plan, including any confirmed assignments
    /// linked by ON DELETE CASCADE. Stored profiles and exports are unaffected.
    pub fn clear_slot_plan(&self, printer_id: &str) -> Result<()> {
        PrinterRevision::nominal(printer_id)?;
        self.connection
            .execute("DELETE FROM slot_plan WHERE printer_id=?", [printer_id])?;
        Ok(())
    }

    /// Replace a printer's plan as one write, including the JSON used by
    /// older callers. A failed validation leaves the previous plan intact.
    pub fn confirm_slots(
        &self,
        printer_revision_id: &str,
        slots: &[SlotAssignment],
    ) -> Result<SlotConfirmation> {
        let tx =
            rusqlite::Transaction::new_unchecked(&self.connection, TransactionBehavior::Immediate)?;
        let printer = self.printer_revision(printer_revision_id)?.snapshot;
        let mut slots = slots.to_vec();
        slots.sort_by_key(|s| s.slot);
        let confirmation = SlotConfirmation {
            printer_id: printer.printer_id,
            printer_revision_id: printer.revision_id,
            confirmed_at: timestamp(&tx)?,
            slots,
        };
        tx.execute(
            "DELETE FROM slot_plan WHERE printer_id=?",
            [&confirmation.printer_id],
        )?;
        confirmation.insert(&tx)?;
        tx.commit()?;
        Ok(confirmation)
    }

    pub fn slot_confirmation(&self, printer_id: &str) -> Result<Option<SlotConfirmation>> {
        let mut stmt=self.connection.prepare("SELECT p.printer_revision_id,p.confirmed_at,p.plan,s.slot,s.profile_revision_id,s.color
            FROM slot_plan p LEFT JOIN slot_assignment s ON p.printer_id=s.printer_id
            WHERE p.printer_id=? AND p.printer_revision_id IS NOT NULL ORDER BY s.slot")?;
        let mut rows = stmt.query([printer_id])?;
        let Some(first) = rows.next()? else {
            return Ok(None);
        };
        let plan: Vec<u8> = first.get(2)?;
        let mut result = SlotConfirmation {
            printer_id: printer_id.into(),
            printer_revision_id: first.get(0)?,
            confirmed_at: first.get(1)?,
            slots: vec![],
        };
        let mut row = first;
        loop {
            let index: u8 = row.get(3)?;
            result.slots.push(SlotAssignment {
                slot: (index != 0).then_some(index),
                profile_revision_id: row.get(4)?,
                color: row.get(5)?,
            });
            if let Some(next) = rows.next()? {
                row = next;
            } else {
                break;
            }
        }
        ensure!(
            result.plan(&self.connection)? == plan,
            "Slot assignments differ from the saved material plan"
        );
        Ok(Some(result))
    }
}
