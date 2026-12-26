# The protected service. The counter lives in memory only; every 0.2 s it is also saved on the second disk.
import http.server,json,threading,time,os
n=0; boot=os.urandom(4).hex(); churn=int(os.environ.get("CHURN","0"))
def tick():
    global n
    while True: time.sleep(.1); n+=1
def save():
    while True:
        time.sleep(.2)
        with open("/data/new","w") as f: f.write(str(n)); f.flush(); os.fsync(f.fileno())
        os.rename("/data/new","/data/counter")
def dirty():
    b=bytearray(128<<20); i=0
    while True:
        time.sleep(.05)
        for _ in range(churn*(1<<20)//20//4096): b[i]=(b[i]+1)&255; i=(i+4096)%len(b)
writes={}
class H(http.server.BaseHTTPRequestHandler):
    protocol_version="HTTP/1.1"; wbufsize=65536
    def reply(s,what):
        b=json.dumps(what).encode(); s.send_response(200); s.send_header("Content-Length",str(len(b))); s.end_headers(); s.wfile.write(b)
    def do_POST(s):
        w=s.rfile.read(int(s.headers["Content-Length"])).decode(); s.reply({"index":writes.setdefault(w,len(writes))})
    def do_GET(s):
        if s.path=="/log": return s.reply(list(writes))
        try: disk=int(open("/data/counter").read())
        except Exception as e: disk=repr(e)
        s.reply({"counter":n,"boot":boot,"disk":disk})
    def log_message(*a): pass
for t in [tick,save]+([dirty] if churn else []): threading.Thread(target=t,daemon=True).start()
http.server.ThreadingHTTPServer(("",8080),H).serve_forever()
