"""Downloads one magnet link into a folder that LinkAgent made for it. Says how it goes as one line of JSON a second. It
begins with the files once "go" is written to it, and ends when nobody writes to it any more."""
import fcntl, json, os, sys, threading, time

def say(**m):
    print(json.dumps(m), flush=True)

try:
    import libtorrent as lt
except ImportError:
    say(error="Magnet links need libtorrent for Python, which comes with qBittorrent.")
    sys.exit(1)

magnet, home = sys.argv[1:3]
lock = open(os.path.join(home, "lock"), "w")
# The one before may still be writing.
fcntl.flock(lock, fcntl.LOCK_EX)
saved = os.path.join(home, "resume")
go, end = threading.Event(), threading.Event()

def listen():
    for line in sys.stdin:
        if line.strip() == "go":
            go.set()
    end.set()

threading.Thread(target=listen, daemon=True).start()
# No ports are opened in the router, and others get at most 1 MB/s.
s = lt.session({"enable_upnp": False, "enable_natpmp": False, "enable_lsd": False, "upload_rate_limit": 1 << 20,
                "alert_mask": lt.alert.category_t.storage_notification | lt.alert.category_t.error_notification})
try:
    with open(saved, "rb") as f:
        p = lt.read_resume_data(f.read())
except Exception:
    p = lt.parse_magnet_uri(magnet)
p.save_path = os.path.join(home, "files")
F = lt.torrent_flags
p.flags = (p.flags | F.default_dont_download) & ~F.paused & ~F.auto_managed
h = s.add_torrent(p)
CHECKING = (lt.torrent_status.checking_files, lt.torrent_status.checking_resume_data)

def alerts(want=None, wait=0.0):
    until = time.time() + wait
    while True:
        for a in s.pop_alerts():
            if isinstance(a, lt.save_resume_data_alert):
                with open(saved + ".new", "wb") as f:
                    f.write(lt.write_resume_data_buf(a.params))
                os.replace(saved + ".new", saved)
                if want == "resume":
                    return
            elif isinstance(a, lt.save_resume_data_failed_alert) and want == "resume":
                return
        if time.time() >= until:
            return
        s.wait_for_alert(200)

def keep(wait=0.0):
    h.save_resume_data(lt.torrent_handle.save_info_dict)
    alerts("resume", wait)

begun, kept, over = False, 0.0, False
while not end.is_set():
    st = h.status()
    if st.errc.value():
        say(error=st.errc.message())
        break
    m = {"name": st.name, "peers": st.num_peers}
    if st.has_metadata:
        t = h.torrent_file()
        m["size"] = t.total_size()
        if go.is_set() and not begun:
            h.unset_flags(F.default_dont_download)
            h.prioritize_files([4] * t.num_files())
            begun = True
        m["done"] = st.total_done
        m["speed"] = st.download_payload_rate
        if time.time() - kept > 60:
            kept = time.time()
            keep()
        if begun and st.state not in CHECKING and st.total_wanted > 0 and st.total_wanted_done >= st.total_wanted:
            over = True
            break
    say(**m)
    alerts()
    (end if begun else go).wait(1)
if h.status().has_metadata:
    keep(4)
s.pause()
# Everything is on the drive once it is gone.
del h
del s
if over:
    say(over=True)
