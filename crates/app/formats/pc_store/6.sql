CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value);
CREATE TABLE IF NOT EXISTS kept (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS sealed (name TEXT PRIMARY KEY, sealed BLOB NOT NULL);
CREATE TABLE IF NOT EXISTS peers (
    key TEXT PRIMARY KEY,
    device TEXT NOT NULL,
    name TEXT NOT NULL,
    address TEXT,
    since_ms INTEGER NOT NULL,
    heard_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS removed_peers (key TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS push_seats (
    phone TEXT PRIMARY KEY,
    said_ms INTEGER NOT NULL,
    address TEXT,
    seal TEXT,
    pusher TEXT CHECK (pusher IN ('apple', 'google')),
    CHECK ((address IS NULL) = (seal IS NULL) AND (address IS NULL) = (pusher IS NULL))
);
CREATE TABLE IF NOT EXISTS invite (
    only INTEGER PRIMARY KEY CHECK (only = 1),
    secret TEXT NOT NULL,
    until_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS links (
    key TEXT PRIMARY KEY,
    state TEXT NOT NULL CHECK (state IN ('linked', 'dropped', 'other_version')),
    changed_ms INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS doors (name TEXT PRIMARY KEY, port INTEGER NOT NULL, token TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS jobs (name TEXT PRIMARY KEY, held INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS job_moves (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    job TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    was TEXT,
    was_name TEXT,
    now TEXT,
    now_name TEXT,
    why TEXT
);
CREATE TABLE IF NOT EXISTS connector_states (
    relay TEXT NOT NULL,
    name TEXT NOT NULL,
    state TEXT NOT NULL,
    tools INTEGER,
    status INTEGER,
    icon TEXT,
    PRIMARY KEY (relay, name)
);
CREATE TABLE IF NOT EXISTS channel_states (kind TEXT PRIMARY KEY, state TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    kind TEXT NOT NULL,
    email TEXT,
    plan TEXT
);
CREATE TABLE IF NOT EXISTS footprints (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    origin TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    tool TEXT NOT NULL,
    input TEXT,
    ok INTEGER NOT NULL,
    result TEXT,
    skilled INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS footprints_origin ON footprints (origin, seq);
CREATE TABLE IF NOT EXISTS footprint_reads (origin TEXT PRIMARY KEY, read_seq INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS site_browsers (
    site TEXT NOT NULL,
    host TEXT NOT NULL,
    pc TEXT NOT NULL,
    opened_ms INTEGER NOT NULL,
    logged_in_ms INTEGER,
    shut_ms INTEGER,
    PRIMARY KEY (site, host, pc)
);
CREATE TABLE IF NOT EXISTS window_places (
    window TEXT PRIMARY KEY,
    x REAL NOT NULL,
    y REAL NOT NULL,
    width REAL NOT NULL,
    height REAL NOT NULL,
    maximized INTEGER NOT NULL
);
