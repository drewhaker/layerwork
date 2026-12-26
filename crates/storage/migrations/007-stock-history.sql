-- Availability is a current state. Retain evidence that a spool was managed
-- even after clearing its label, unloading it or marking it unavailable.
ALTER TABLE filament ADD COLUMN managed INTEGER NOT NULL DEFAULT 0 CHECK(managed IN (0,1));

-- Older and current slot plans map revision IDs to trays (1–4) or an
-- external spool (null). Leave opaque legacy blobs unchanged.
CREATE VIEW planned_filament AS
SELECT s.printer_id, p.filament_id
FROM slot_plan s
JOIN json_each(CASE WHEN json_valid(CAST(s.plan AS TEXT))
                    THEN CAST(s.plan AS TEXT) ELSE '{}' END) j
JOIN profile_revision p ON p.revision_id=j.key
WHERE typeof(j.key)='text' AND
    (j.type='null' OR (j.type='integer' AND j.value BETWEEN 1 AND 4));

UPDATE filament SET managed=1
WHERE available OR archived OR spool_label<>''
   OR filament_id IN (SELECT filament_id FROM profile_revision WHERE archived)
   OR filament_id IN (SELECT filament_id FROM planned_filament)
   OR filament_id IN (
       SELECT p.filament_id FROM slot_assignment s
       JOIN profile_revision p ON p.revision_id=s.profile_revision_id
   );

CREATE TRIGGER managed_by_plan_insert AFTER INSERT ON slot_plan
BEGIN
    UPDATE filament SET managed=1 WHERE filament_id IN (
        SELECT filament_id FROM planned_filament WHERE printer_id=NEW.printer_id
    );
END;
CREATE TRIGGER managed_by_plan_update AFTER UPDATE OF plan ON slot_plan
BEGIN
    UPDATE filament SET managed=1 WHERE filament_id IN (
        SELECT filament_id FROM planned_filament WHERE printer_id=NEW.printer_id
    );
END;
-- A legacy plan can arrive before the referenced revision is restored.
CREATE TRIGGER managed_by_existing_plan AFTER INSERT ON profile_revision
WHEN EXISTS (SELECT 1 FROM planned_filament WHERE filament_id=NEW.filament_id)
BEGIN
    UPDATE filament SET managed=1 WHERE filament_id=NEW.filament_id;
END;
CREATE TRIGGER managed_by_revision_archive AFTER UPDATE OF archived ON profile_revision
BEGIN
    UPDATE filament SET managed=1 WHERE filament_id=NEW.filament_id;
END;
PRAGMA user_version=7;
