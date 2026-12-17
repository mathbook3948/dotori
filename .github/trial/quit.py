import json, os, socket, sqlite3, sys
db = os.path.join(os.environ["APPDATA"], "dotori", "pc.sqlite3")
port, token = sqlite3.connect(db).execute("SELECT port, token FROM doors WHERE name='daemon'").fetchone()
s = socket.create_connection(("127.0.0.1", port))
s.sendall((json.dumps({"token": token}) + "\n").encode())
s.sendall((json.dumps({"kind": "quit"}) + "\n").encode())
s.shutdown(socket.SHUT_WR)
print("asked to quit on", port)
