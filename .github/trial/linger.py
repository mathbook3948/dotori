import subprocess, sys, time
child = subprocess.Popen([sys.argv[1], "mcp"], stdin=subprocess.PIPE, stdout=subprocess.DEVNULL)
print("lingering", child.pid, flush=True)
time.sleep(600)
