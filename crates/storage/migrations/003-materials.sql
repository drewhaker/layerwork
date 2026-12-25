-- Existing material profiles are independent root revisions. The revision ID
-- doubles as their initial identity so old project snapshots still resolve.
CREATE TABLE filament (
    filament_id TEXT PRIMARY KEY NOT NULL
);
ALTER TABLE profile_revision RENAME TO legacy_profile;
CREATE TABLE profile_revision (
    revision_id TEXT PRIMARY KEY NOT NULL,
    filament_id TEXT NOT NULL REFERENCES filament(filament_id),
    parent_id TEXT CHECK(parent_id <> revision_id),
    profile BLOB NOT NULL,
    archived INTEGER NOT NULL DEFAULT 0 CHECK(archived IN (0,1)),
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(filament_id, revision_id),
    FOREIGN KEY(filament_id, parent_id) REFERENCES profile_revision(filament_id, revision_id)
);
INSERT INTO filament(filament_id) SELECT revision_id FROM legacy_profile;
INSERT INTO profile_revision(revision_id, filament_id, profile, created_at)
    SELECT revision_id, revision_id, profile, created_at FROM legacy_profile ORDER BY rowid;
DROP TABLE legacy_profile;

CREATE TABLE process_revision (
    revision_id TEXT PRIMARY KEY NOT NULL,
    body BLOB NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
);
CREATE TABLE linked_revision (
    revision_id TEXT PRIMARY KEY NOT NULL,
    process_id TEXT NOT NULL REFERENCES process_revision(revision_id),
    body BLOB NOT NULL,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
    UNIQUE(revision_id, process_id)
);
CREATE TABLE linked_member (
    link_id TEXT NOT NULL REFERENCES linked_revision(revision_id),
    position INTEGER NOT NULL CHECK(position BETWEEN 0 AND 3),
    profile_id TEXT NOT NULL REFERENCES profile_revision(revision_id),
    PRIMARY KEY (link_id, position),
    UNIQUE(link_id, profile_id)
);
CREATE TABLE material_media (
    sha256 TEXT PRIMARY KEY NOT NULL CHECK(length(sha256) = 64),
    content BLOB NOT NULL CHECK(length(content) BETWEEN 1 AND 16777216)
);
CREATE TABLE test_result (
    test_id TEXT PRIMARY KEY NOT NULL,
    profile_id TEXT REFERENCES profile_revision(revision_id),
    link_id TEXT,
    process_id TEXT NOT NULL REFERENCES process_revision(revision_id),
    printer TEXT NOT NULL,
    nozzle_mm REAL NOT NULL CHECK(nozzle_mm > 0),
    surface TEXT NOT NULL,
    outcome TEXT NOT NULL CHECK(outcome IN ('success', 'failure', 'inconclusive')),
    notes TEXT NOT NULL,
    details BLOB NOT NULL,
    photo_sha256 TEXT REFERENCES material_media(sha256),
    recorded_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ','now')),
    CHECK((profile_id IS NULL) <> (link_id IS NULL)),
    FOREIGN KEY(link_id, process_id) REFERENCES linked_revision(revision_id, process_id)
);
PRAGMA user_version=3;
