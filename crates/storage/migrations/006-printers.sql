-- The application seeds validated printer snapshots inside this migration.
CREATE TABLE printer_revision (
    printer_id TEXT NOT NULL,
    revision_id TEXT PRIMARY KEY NOT NULL,
    profile TEXT NOT NULL CHECK (
        json_valid(profile) AND
        json_extract(profile,'$.revision_id') IS revision_id AND
        json_extract(profile,'$.printer_id') IS printer_id
    ),
    created_at TEXT NOT NULL CHECK (strftime('%Y-%m-%dT%H:%M:%fZ',created_at) IS created_at),
    UNIQUE (printer_id,revision_id)
);
CREATE TRIGGER prevent_printer_replacement BEFORE INSERT ON printer_revision
WHEN EXISTS (SELECT 1 FROM printer_revision WHERE revision_id=NEW.revision_id)
BEGIN SELECT RAISE(ABORT,'Printer revision already exists'); END;
CREATE TRIGGER prevent_printer_edit BEFORE UPDATE ON printer_revision
BEGIN SELECT RAISE(ABORT,'Printer revision is immutable'); END;
CREATE TRIGGER prevent_printer_deletion BEFORE DELETE ON printer_revision
BEGIN SELECT RAISE(ABORT,'Printer revision is immutable'); END;

-- Older plans have only a JSON blob. Preserve it verbatim and avoid
-- inferring a hardware revision, color or confirmation that was never saved.
ALTER TABLE slot_plan ADD COLUMN printer_revision_id TEXT REFERENCES printer_revision(revision_id);
CREATE UNIQUE INDEX confirmed_plan ON slot_plan(printer_id,printer_revision_id,confirmed_at);
CREATE TABLE slot_assignment (
    printer_id TEXT NOT NULL,
    printer_revision_id TEXT NOT NULL,
    slot INTEGER NOT NULL CHECK (slot BETWEEN 0 AND 4), -- 0 = external spool
    profile_revision_id TEXT NOT NULL REFERENCES profile_revision(revision_id),
    color TEXT NOT NULL CHECK (length(color)=7 AND substr(color,1,1)='#'
        AND substr(color,2) NOT GLOB '*[^0-9a-fA-F]*'),
    confirmed_at TEXT NOT NULL CHECK (strftime('%Y-%m-%dT%H:%M:%fZ',confirmed_at) IS confirmed_at),
    PRIMARY KEY(printer_id,slot),
    UNIQUE (printer_id,profile_revision_id),
    FOREIGN KEY (printer_id,printer_revision_id) REFERENCES printer_revision(printer_id,revision_id),
    FOREIGN KEY (printer_id,printer_revision_id,confirmed_at)
        REFERENCES slot_plan(printer_id,printer_revision_id,confirmed_at) ON DELETE CASCADE
);
CREATE TRIGGER reset_assignments BEFORE UPDATE ON slot_plan
BEGIN DELETE FROM slot_assignment WHERE printer_id=OLD.printer_id; END;
CREATE TRIGGER exclusive_external_spool BEFORE INSERT ON slot_assignment
WHEN EXISTS (SELECT 1 FROM slot_assignment WHERE printer_id=NEW.printer_id AND
    (slot=0 OR NEW.slot=0))
BEGIN SELECT RAISE(ABORT,'External spool requires a single material'); END;
PRAGMA user_version=6;
