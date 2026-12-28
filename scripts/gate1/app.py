"""The machine that the test protects. It counts in memory, so its answers show whether the memory survived."""
import http.server,json,threading,time,os
n=0; boot=os.urandom(4).hex()
def tick():
    global n
    while True: time.sleep(.1); n+=1
threading.Thread(target=tick,daemon=True).start()
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(s):
        b=json.dumps({"counter":n,"boot":boot}).encode()
        s.send_response(200); s.send_header("Content-Length",str(len(b))); s.end_headers(); s.wfile.write(b)
    def log_message(*a): pass
http.server.ThreadingHTTPServer(("",8080),H).serve_forever()
