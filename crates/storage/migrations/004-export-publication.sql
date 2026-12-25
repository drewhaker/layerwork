-- Only a validated artifact awaiting atomic publication and indexing belongs
-- here. The absolute target may not exist yet when this transaction commits.
CREATE TABLE pending_operation (
    operation_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    path BLOB UNIQUE NOT NULL,
    digest TEXT NOT NULL,
    manifest BLOB NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX pending_for_project ON pending_operation(project_id);
CREATE INDEX export_path ON export(path);
PRAGMA user_version=4;
