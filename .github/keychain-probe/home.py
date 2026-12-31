import json, os, sqlite3, subprocess, sys
from nacl.bindings import crypto_aead_xchacha20poly1305_ietf_encrypt as enc
home, old = sys.argv[1], sys.argv[2]
os.makedirs(home + "/data")
s = sqlite3.connect(home + "/data/settings.sqlite3")
s.executescript("CREATE TABLE parts (name TEXT PRIMARY KEY, value TEXT NOT NULL);CREATE TABLE part_times (name TEXT PRIMARY KEY, changed_ms INTEGER NOT NULL);CREATE TABLE meta (key TEXT PRIMARY KEY, value INTEGER NOT NULL);INSERT INTO meta VALUES ('changes',1);PRAGMA user_version = 1;")
nowhere = "http://127.0.0.1:9"
for name, value in {
    "model": {"provider": "openai-compatible", "base_url": nowhere + "/v1", "model": "fake"},
    "browser": {"path": "no-browser"},
    "memory": {"embeddings": {"base_url": nowhere + "/v1", "model": "fake"}},
    "mcp": [{"name": "notes", "url": nowhere + "/mcp", "token_name": "connector:notes#ab"}],
}.items():
    s.execute("INSERT INTO parts VALUES (?,?)", (name, json.dumps(value)))
s.commit()
key, n = os.urandom(32), os.urandom(24)
seal = lambda name, value: (lambda n: n + enc(value, name.encode(), n, key))(os.urandom(24))
v = sqlite3.connect(home + "/data/vault.sqlite3")
v.executescript(open("../../crates/app/formats/vault/1.sql").read() + "PRAGMA user_version = 1;")
v.execute("INSERT INTO meta VALUES ('vault_id', 4242), ('key_place', 2)")
v.execute("INSERT INTO checks VALUES ('key', ?)", (seal("key", b"dotori vault"),))
for name in [sys.argv[3], "connector:notes#ab"]:
    v.execute("INSERT INTO secrets VALUES (?,?,10)", (name, seal(name, b"made-up")))
v.commit()
subprocess.run(["security", "add-generic-password", "-s", "dotori", "-a", "vault 4242", "-X", key.hex(), "-T", old, "probe.keychain"], check=True)
