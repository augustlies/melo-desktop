-- Upgrade the early two-table prototype without losing existing local tracks.
ALTER TABLE tracks RENAME TO tracks_v1;

CREATE TABLE tracks (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT,
    duration_ms INTEGER NOT NULL DEFAULT 0,
    isrc TEXT,
    recording_mbid TEXT,
    artist_mbid TEXT,
    norm_key TEXT NOT NULL,
    cover_url TEXT,
    cover_local_png TEXT,
    replaygain_db REAL,
    loved INTEGER NOT NULL DEFAULT 0,
    dislike_level INTEGER NOT NULL DEFAULT 0,
    match_status TEXT NOT NULL DEFAULT 'unmatched',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE INDEX idx_tracks_isrc ON tracks(isrc) WHERE isrc IS NOT NULL;
CREATE INDEX idx_tracks_norm ON tracks(norm_key);
CREATE INDEX idx_tracks_loved ON tracks(loved, dislike_level);

INSERT INTO tracks (id, title, artist, album, duration_ms, norm_key, created_at, updated_at)
SELECT id, title, artist, album, COALESCE(duration_ms, 0),
       lower(trim(artist)) || '::' || lower(trim(title)),
       COALESCE(unixepoch(created_at), 0), COALESCE(unixepoch(created_at), 0)
FROM tracks_v1;

CREATE TABLE track_sources (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    source_id TEXT NOT NULL,
    quality_score INTEGER NOT NULL DEFAULT 0,
    match_score REAL NOT NULL DEFAULT 1.0,
    codec TEXT,
    fail_count INTEGER NOT NULL DEFAULT 0,
    last_verified INTEGER NOT NULL,
    UNIQUE(track_id, provider, source_id)
);
CREATE INDEX idx_sources_track ON track_sources(track_id, fail_count, quality_score DESC);

INSERT INTO track_sources (track_id, provider, source_id, last_verified)
SELECT id, source, source_id, COALESCE(unixepoch(created_at), 0)
FROM tracks_v1 WHERE source_id IS NOT NULL;
DROP TABLE tracks_v1;

CREATE TABLE play_events (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    started_at INTEGER NOT NULL,
    played_ms INTEGER NOT NULL,
    duration_ms INTEGER NOT NULL,
    end_reason TEXT NOT NULL,
    is_looped INTEGER NOT NULL DEFAULT 0,
    source_origin TEXT NOT NULL
);
CREATE INDEX idx_events_track_time ON play_events(track_id, started_at DESC);
CREATE INDEX idx_events_started ON play_events(started_at DESC);

CREATE TABLE rec_cooldowns (
    entity_type TEXT NOT NULL,
    entity_key TEXT NOT NULL,
    reason TEXT NOT NULL,
    cooldown_until INTEGER NOT NULL,
    PRIMARY KEY(entity_type, entity_key)
);
CREATE INDEX idx_cooldown_until ON rec_cooldowns(cooldown_until);

CREATE TABLE entity_affinity (
    entity_type TEXT NOT NULL,
    entity_key TEXT NOT NULL,
    score REAL NOT NULL DEFAULT 0.0,
    skip_count INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY(entity_type, entity_key)
);

CREATE TABLE playlists (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    description TEXT,
    cover_url TEXT,
    origin_platform TEXT NOT NULL DEFAULT 'local',
    origin_id TEXT,
    is_pinned INTEGER NOT NULL DEFAULT 0,
    pin_order INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);

CREATE TABLE playlist_tracks (
    playlist_id TEXT NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
    track_id TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY(playlist_id, track_id)
);

CREATE TABLE lyrics_cache (
    track_id TEXT PRIMARY KEY NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
    provider TEXT NOT NULL,
    format TEXT NOT NULL,
    content TEXT NOT NULL,
    translated TEXT,
    fetched_at INTEGER NOT NULL
);

CREATE TABLE artwork_palette_cache (
    cover_hash TEXT PRIMARY KEY NOT NULL,
    seed_argb INTEGER NOT NULL,
    tokens_json TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

INSERT INTO schema_migrations(version) VALUES (2);
