-- Stock belongs to a filament identity. Profile revisions and historical
-- snapshots keep their settings when the physical spool changes.
ALTER TABLE filament ADD COLUMN available INTEGER NOT NULL DEFAULT 1 CHECK(available IN (0,1));
ALTER TABLE filament ADD COLUMN spool_label TEXT NOT NULL DEFAULT '' CHECK(
    length(spool_label) <= 120 AND instr(spool_label, char(0)) = 0
);
ALTER TABLE filament ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1));

-- Upgraded, newly seeded and legacy restored demo profiles all start out
-- unavailable. An explicit user update survives repeated profile saves.
UPDATE filament SET available = 0 WHERE filament_id = 'example-pla-v1';
CREATE TRIGGER demo_requires_stock_confirmation
AFTER INSERT ON filament WHEN NEW.filament_id = 'example-pla-v1'
BEGIN
    UPDATE filament SET available = 0 WHERE filament_id = NEW.filament_id;
END;
PRAGMA user_version=5;
