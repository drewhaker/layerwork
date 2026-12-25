ALTER TABLE project_index ADD COLUMN display_name TEXT;
ALTER TABLE project_index ADD COLUMN archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0, 1));
ALTER TABLE project_index ADD COLUMN open_order INTEGER NOT NULL DEFAULT 0;
CREATE INDEX project_open_order ON project_index(open_order DESC);
PRAGMA user_version=2;
