import os, sqlite3
db = sqlite3.connect(os.path.join(os.environ["APPDATA"], "dotori", "pc.sqlite3"))
db.execute("INSERT OR REPLACE INTO kept (key, value) VALUES ('first_run', 'joined')")
db.commit()
print(db.execute("SELECT * FROM kept").fetchall())
