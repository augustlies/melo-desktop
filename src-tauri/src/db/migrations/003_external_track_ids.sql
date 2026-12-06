-- Metadata identifiers are separate from playable audio sources.
CREATE TABLE external_track_ids (
    provider TEXT NOT NULL,
    external_id TEXT NOT NULL,
    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    PRIMARY KEY(provider, external_id)
);
CREATE INDEX idx_external_track ON external_track_ids(track_id);
INSERT INTO schema_migrations(version) VALUES (3);
