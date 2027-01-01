# The conversation beside the icon in the taskbar, and its other pages, with a made-up phone.
mkdir -p "$R/demo/data/phone"
python3 -I - "$R/demo/data" <<'P'
import json,sys,secrets
d=sys.argv[1]
json.dump([{"id":secrets.token_hex(16),"name":"Demo phone","key":secrets.token_hex(32),"paired":"2027-01-01T00:00:00Z","relay_token":""}],open(d+"/devices.json","w"))
names=["Calendar","Camera","Clock","Files","Gallery","Maps","Music","Notes","Phone","Photos","Radio","Settings","Translate","Video","Weather","Calculator","Books","Chess","Mail","Messages"]
json.dump([{"package":"demo."+n.lower(),"name":n} for n in names],open(d+"/phone/apps.json","w"))
json.dump({"demo."+n.lower():9-i for i,n in enumerate(names[:8])},open(d+"/phone/used.json","w"))
P
agent start </dev/null; sleep 1
say "how hot is my laptp" 1.5
ev 'desktops()[0].widgets().forEach(function(w){ w.remove() })'; sleep 1
ev 'desktops()[0].addWidget("app.linkagent.widget", 32, 416, 416, 368)'; sleep 3
near(){ busctl --user call app.linkagent /app/linkagent app.linkagent.Agent1 Near >/dev/null; sleep 1.2; }
sleep 4; near; sleep 1; shot tray1
mouse move:${A:-1727,448} wait:300 click wait:1200; shot tray2
mouse move:${B:-1600,690} wait:300 click wait:500; shot tray3
mouse move:${C:-1850,448} wait:300 click wait:1200; shot tray4
# The wheel over the volume's dots moves the page and nothing else.
mouse move:1700,710 wait:300 ${WHEEL:-wheel:60 wait:60 wheel:60} wait:900; shot tray5
agent stop
