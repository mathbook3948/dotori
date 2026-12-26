
CREATE TABLE IF NOT EXISTS records (
    id TEXT PRIMARY KEY,
    device TEXT NOT NULL,
    at_ms INTEGER NOT NULL,
    kind TEXT NOT NULL,
    channel TEXT,
    place TEXT,
    sender_id TEXT,
    sender_name TEXT,
    role TEXT,
    text TEXT,
    line TEXT NOT NULL,
    topic TEXT
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS arrived (
    seq INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE
);
CREATE TRIGGER IF NOT EXISTS records_never_change BEFORE UPDATE ON records
WHEN OLD.kind != 'unread' OR NEW.id != OLD.id OR NEW.device != OLD.device OR NEW.line != OLD.line
BEGIN SELECT RAISE(ABORT, 'the raw record never changes'); END;
CREATE TABLE IF NOT EXISTS forgotten (
    n INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE,
    device TEXT NOT NULL,
    held INTEGER NOT NULL DEFAULT 0
);
DROP TRIGGER IF EXISTS records_never_shrink;
CREATE TRIGGER IF NOT EXISTS records_shrink_only_when_forgotten BEFORE DELETE ON records
WHEN NOT EXISTS (SELECT 1 FROM forgotten WHERE id = OLD.id)
BEGIN SELECT RAISE(ABORT, 'the raw record loses only what the owner asked to forget'); END;
CREATE TRIGGER IF NOT EXISTS forgotten_never_changes BEFORE UPDATE ON forgotten
WHEN NEW.n != OLD.n OR NEW.id != OLD.id OR NEW.device != OLD.device OR NEW.held < OLD.held
BEGIN SELECT RAISE(ABORT, 'what was forgotten stays forgotten'); END;
CREATE TRIGGER IF NOT EXISTS forgotten_never_shrinks BEFORE DELETE ON forgotten
BEGIN SELECT RAISE(ABORT, 'what was forgotten stays forgotten'); END;
