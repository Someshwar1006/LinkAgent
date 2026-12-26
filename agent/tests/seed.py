"""Has a small torrent and tells everybody who asks on this computer where it is. Prints its magnet link."""
import http.server, os, socket, sys, threading, time
import libtorrent as lt
home = sys.argv[1]
top = os.path.join(home, "Two files")
os.makedirs(top)
for name, n in (("a.bin", 700_000), ("b.txt", 5_000)):
    with open(os.path.join(top, name), "wb") as f:
        f.write(bytes(i * 7 % 251 for i in range(n)))
with socket.socket() as x:
    x.bind(("127.0.0.1", 0))
    port = x.getsockname()[1]

class Tracker(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        body = lt.bencode({b"interval": 5, b"peers": socket.inet_aton("127.0.0.1") + port.to_bytes(2, "big")})
        self.send_response(200)
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a):
        pass

web = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Tracker)
threading.Thread(target=web.serve_forever, daemon=True).start()
fs = lt.file_storage()
lt.add_files(fs, top)
t = lt.create_torrent(fs, 65536)
t.add_tracker(f"http://127.0.0.1:{web.server_port}/announce")
lt.set_piece_hashes(t, home)
info = lt.torrent_info(t.generate())
s = lt.session({"listen_interfaces": f"127.0.0.1:{port}", "enable_dht": False, "enable_lsd": False, "enable_upnp": False, "enable_natpmp": False, "upload_rate_limit": 150_000, "allow_multiple_connections_per_ip": True})
h = s.add_torrent({"ti": info, "save_path": home, "flags": lt.torrent_flags.seed_mode})
print(lt.make_magnet_uri(info), flush=True)
sys.stdin.read()
