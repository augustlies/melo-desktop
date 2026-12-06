-- One durable feedback row per engine load, including across application restarts.
ALTER TABLE play_events ADD COLUMN session_id TEXT;
CREATE UNIQUE INDEX idx_events_session ON play_events(session_id) WHERE session_id IS NOT NULL;
CREATE INDEX idx_tracks_recording ON tracks(recording_mbid) WHERE recording_mbid IS NOT NULL;
CREATE TABLE track_tags (
    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    tag TEXT NOT NULL,
    PRIMARY KEY(track_id, tag)
);
-- Keep negative feedback separate so it decays even for a favorite artist with positive affinity.
ALTER TABLE entity_affinity ADD COLUMN penalty REAL NOT NULL DEFAULT 0.0;
ALTER TABLE entity_affinity ADD COLUMN penalty_updated INTEGER NOT NULL DEFAULT 0;
INSERT INTO schema_migrations(version) VALUES (4);
