import json, os, socket, sqlite3, sys, time
db = os.path.join(os.environ["APPDATA"], "dotori", "pc.sqlite3")
row = None
for _ in range(120):
    try:
        row = sqlite3.connect(db).execute("SELECT port, token FROM doors WHERE name='daemon'").fetchone()
    except sqlite3.Error as error:
        print("not yet:", error)
    if row:
        break
    time.sleep(1)
port, token = row
s = socket.create_connection(("127.0.0.1", port))
s.sendall((json.dumps({"token": token}) + "\n").encode())
s.sendall((json.dumps({"kind": "quit"}) + "\n").encode())
s.shutdown(socket.SHUT_WR)
print("asked to quit on", port)
