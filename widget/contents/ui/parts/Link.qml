import QtQuick
import org.kde.plasma.workspace.dbus as DBus

// The connection to the LinkAgent program on this laptop, and what it last said.
Item {
    id: link
    property string service: "app.linkagent"
    readonly property bool up: watcher.registered
    property var rev: 0
    property var jobs: []
    property string after: ""
    property var laptop: ({})
    property var phones: []
    // The reminder that comes next, and how many chats on the phone are new.
    property var next: null
    property var missed: null
    property string pictures: ""
    // The phone's newest photos, its apps, and whether sound is shared.
    property var photos: []
    property var apps: []
    // Set by whatever shows them. The number says when there is a new list.
    property bool wantsApps: false
    property int appsRev: -1
    onWantsAppsChanged: if (up && wantsApps) loadApps()
    property var sound: null
    // What agents and builds say about their work, newest first.
    property var reports: []
    readonly property var works: reports.filter(r => r.phase === "running" || r.phase === "waiting")
    property bool away: false
    property bool busy: false
    property bool again: false
    // The phone to talk about: one that is here, or else the first.
    readonly property var main: phones.find(p => p.here) ?? phones[0] ?? null
    readonly property color dot: !up ? "#ffb3a1" : main?.here ? "#8ee3b0" : away && main ? "#b9a7f5" : "#3a3f66"
    readonly property string brief: !up ? "Not running" : !main ? "No phone yet" : main.here ? ({ cable: "By cable", bluetooth: "Bluetooth" }[main.via] ?? "Connected") + (main.battery != null ? ", " + main.battery + "%" : "") : away ? "Away" : "Not connected"
    readonly property var running: jobs.filter(j => j.phase === "running" || j.phase === "paused")
    // The lines of the conversation as JSON, so that a changed line only redraws itself.
    readonly property ListModel lines: ListModel {}
    signal grown()
    signal wanted(int n, string what)

    function call(member, signature, args, good, bad) {
        const r = DBus.SessionBus.asyncCall({ service: service, path: "/app/linkagent", iface: "app.linkagent.Agent1", member: member, arguments: args, signature: signature })
        r.finished.connect(() => {
            if (r.isError) { if (bad) bad(String(r.error.message)) }
            else if (good) good(r.values.length > 1 ? r.values : r.value)
            r.destroy()
        })
    }
    function say(text, bad) { call("Say", "(s)", [text], null, bad) }
    function pick(ask, n) { call("Pick", "(si)", [ask, n]) }
    function run(text, done) { call("Run", "(s)", [text], v => { if (done) done(v[0], v[1]) }) }
    function job(id, what) { call("Job", "(ss)", [id, what]) }
    function loadApps() { call("Apps", "", [], v => { apps = JSON.parse(v) }) }
    // The one that is being opened. Its window takes a moment, longer if the phone has to be unlocked first.
    property string opening: ""
    function busyWith(name) { return name !== opening ? "" : main?.locked ? "Unlock phone" : "Opening" }
    function openApp(name) { opening = name; opens.restart(); call("OpenApp", "(s)", [name]) }
    Timer { id: opens; interval: link.main?.locked ? 20000 : 5000; onTriggered: link.opening = "" }
    function sendFile(url) { call("SendFile", "(s)", [decodeURIComponent(String(url).replace(/^file:\/\//, ""))]) }
    function told(list) { call("Jobs", "(s)", [JSON.stringify(list)]) }

    function refresh() {
        if (busy) { again = true; return }
        busy = true
        call("State", "(t)", [rev], text => {
            busy = false
            take(JSON.parse(text))
            if (again) { again = false; refresh() }
        }, () => { busy = false; again = false })
    }
    function take(s) {
        const n = s.news
        let more = false
        for (const l of n.lines) {
            const json = JSON.stringify(l)
            let i = lines.count - 1
            while (i >= 0 && lines.get(i).key !== l.id) i--
            if (i >= 0) lines.setProperty(i, "json", json)
            else { lines.append({ key: l.id, json: json }); more = true }
        }
        while (lines.count > 200) lines.remove(0)
        if (n.jobs) { jobs = n.jobs; after = n.after }
        if (n.laptop) laptop = n.laptop
        if (n.reports) reports = n.reports.slice().sort((a, b) => b.at - a.at)
        phones = s.phones
        pictures = s.pictures
        if (JSON.stringify(s.next ?? null) !== JSON.stringify(next)) next = s.next ?? null
        if (JSON.stringify(s.missed ?? null) !== JSON.stringify(missed)) missed = s.missed ?? null
        if (JSON.stringify(s.photos ?? []) !== JSON.stringify(photos)) photos = s.photos ?? []
        sound = s.sound ?? null
        away = s.away
        if ((s.apps ?? 0) !== appsRev) { appsRev = s.apps ?? 0; if (wantsApps) loadApps() }
        rev = n.rev
        if (more || n.lines.length) grown()
    }
    onUpChanged: if (up) { rev = 0; appsRev = -1; busy = false; lines.clear(); refresh() } else { jobs = [] }
    Component.onCompleted: if (up) refresh()
    DBus.DBusServiceWatcher { id: watcher; busType: DBus.BusType.Session; watchedService: link.service }
    DBus.SignalWatcher {
        busType: DBus.BusType.Session
        service: link.service
        path: "/app/linkagent"
        iface: "app.linkagent.Agent1"
        enabled: link.up
        function dbusChanged(rev) { link.refresh() }
        function dbusWanted(n, what) { link.wanted(Number(n), String(what)) }
    }
    // A phone that leaves does not say so.
    Timer { interval: 30000; repeat: true; running: link.up && link.visible && link.phones.some(p => p.here); onTriggered: link.refresh() }
}
