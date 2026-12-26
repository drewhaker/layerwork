//! Mutable physical stock shared by all revisions of a filament.
use crate::Library;
use anyhow::{ensure, Context, Result};
use rusqlite::{params, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilamentStock {
    pub filament_id: String,
    /// User's availability choice. Archiving temporarily overrides it.
    pub available: bool,
    /// Optional free-form physical label. Blank means unset.
    pub spool_label: String,
    pub archived: bool,
}

impl FilamentStock {
    pub fn is_available(&self) -> bool {
        self.available && !self.archived
    }

    fn validate(&self) -> Result<()> {
        ensure!(!self.filament_id.trim().is_empty(), "Choose a filament");
        ensure!(
            self.spool_label.chars().count() <= 120
                && !self.spool_label.chars().any(char::is_control),
            "Use up to 120 characters without control characters for the spool label"
        );
        Ok(())
    }
}

fn read_stock(row: &Row<'_>) -> rusqlite::Result<FilamentStock> {
    Ok(FilamentStock {
        filament_id: row.get(0)?,
        available: row.get(1)?,
        spool_label: row.get(2)?,
        archived: row.get(3)?,
    })
}

impl Library {
    /// Includes unavailable and archived filaments so they can be restocked.
    pub fn inventory(&self) -> Result<Vec<FilamentStock>> {
        let mut statement = self.connection.prepare(
            "SELECT filament_id,available,spool_label,archived
             FROM filament ORDER BY filament_id",
        )?;
        let rows = statement.query_map([], read_stock)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn stock(&self, filament_id: &str) -> Result<FilamentStock> {
        self.connection
            .query_row(
                "SELECT filament_id,available,spool_label,archived
                 FROM filament WHERE filament_id=?",
                [filament_id],
                read_stock,
            )
            .optional()?
            .context("Choose an existing filament")
    }

    /// Changes to physical stock leave all profile revisions untouched.
    pub fn save_stock(&self, stock: &FilamentStock) -> Result<()> {
        self.write_stock(stock, true)
    }

    /// A read-only older library may have no marker. In that case preserve
    /// visibility instead of guessing that a record is an unused placeholder.
    pub fn managed_stock(&self) -> Result<BTreeSet<String>> {
        let query = if self.is_read_only()
            && !self.connection.query_row(
                "SELECT EXISTS(SELECT 1 FROM pragma_table_info('filament') WHERE name='managed')",
                [],
                |row| row.get::<_, bool>(0),
            )? {
            "SELECT filament_id FROM filament"
        } else {
            "SELECT filament_id FROM filament WHERE managed"
        };
        let mut statement = self.connection.prepare(query)?;
        let rows = statement.query_map([], |row| row.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub(super) fn write_stock(&self, stock: &FilamentStock, managed: bool) -> Result<()> {
        stock.validate()?;
        let changed = self.connection.execute(
            "UPDATE filament SET available=?,spool_label=?,archived=?,managed=(managed OR ?)
             WHERE filament_id=?",
            params![
                stock.available,
                stock.spool_label,
                stock.archived,
                managed,
                stock.filament_id
            ],
        )?;
        ensure!(changed == 1, "Choose an existing filament");
        Ok(())
    }
}
