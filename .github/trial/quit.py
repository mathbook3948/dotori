# Asks the daemon to quit the way 0.1.4's ask_to_quit does (hello with build, read the
# welcome, send quit, shut down writing, close at once), or with --drain the fixed way:
# keep reading until the daemon says it quits.
import json, os, socket, sqlite3, sys, time
app, how = sys.argv[1], sys.argv[2]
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
st = os.stat(app)
build = f"{st.st_size}-{st.st_mtime_ns}"
s = socket.create_connection(("127.0.0.1", port))
s.sendall((json.dumps({"token": token, "build": build}) + "\n").encode())
f = s.makefile("rb")
print("welcome:", f.readline()[:200], flush=True)
s.sendall((json.dumps({"kind": "quit"}) + "\n").encode())
s.shutdown(socket.SHUT_WR)
if how == "drain":
    s.settimeout(30)
    n = 0
    for line in f:
        n += 1
        if b'"quitting"' in line:
            print("heard quitting after", n, "lines", flush=True)
            break
else:
    f.close(); s.close()
print("asked to quit on", port, "by", how, flush=True)
