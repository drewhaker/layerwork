CREATE TABLE project_index (
    project_id TEXT PRIMARY KEY NOT NULL,
    root BLOB NOT NULL,
    last_known_head TEXT NOT NULL,
    last_opened TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE profile_revision (
    revision_id TEXT PRIMARY KEY NOT NULL,
    profile BLOB NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE slot_plan (
    printer_id TEXT PRIMARY KEY NOT NULL,
    plan BLOB NOT NULL,
    confirmed_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE export (
    export_id TEXT PRIMARY KEY NOT NULL,
    project_id TEXT NOT NULL,
    revision TEXT NOT NULL,
    path BLOB NOT NULL,
    digest TEXT NOT NULL,
    manifest BLOB NOT NULL,
    state TEXT NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE INDEX export_by_project ON export(project_id,created_at);
CREATE TABLE export_event (
    event_id INTEGER PRIMARY KEY,
    export_id TEXT NOT NULL REFERENCES export(export_id),
    state TEXT NOT NULL,
    detail TEXT NOT NULL,
    occurred_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
PRAGMA user_version=1;
