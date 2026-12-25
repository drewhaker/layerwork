//! The index and journal compare native path BLOBs. Reject malformed data
//! when loading a row instead of silently switching to a different file.
use std::path::PathBuf;

pub(super) fn get(row: &rusqlite::Row<'_>, column: usize) -> rusqlite::Result<PathBuf> {
    layerwork_fs::decode_path(row.get(column)?).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(column, rusqlite::types::Type::Blob, Box::new(e))
    })
}
