import QtQuick
import org.kde.notificationmanager as Notes

// KDE's own list of downloads and copies. It is told to LinkAgent, so that the phone can see and pause them.
Item {
    id: desk
    property var link
    property bool dirty: false
    visible: false
    Notes.Notifications {
        id: model
        showNotifications: false
        showJobs: true
        showExpired: true
        showDismissed: true
        groupMode: Notes.Notifications.GroupDisabled
        limit: 0
    }
    // Ended and cleared away before the last state was told.
    property var ended: []
    Instantiator {
        id: all
        model: model
        delegate: QtObject {
            id: one
            required property int index
            required property var model
            readonly property var d: model.jobDetails
            readonly property int n: model.notificationId ?? 0
            readonly property string phase: model.jobState === Notes.Notifications.JobStateStopped ? (model.jobError ? "failed" : "done") : model.jobState === Notes.Notifications.JobStateSuspended ? "paused" : "running"
            readonly property var info: ({
                n: n, name: desk.name(model, d), by: model.applicationName || "KDE", phase: phase,
                percent: phase === "done" ? 100 : model.percentage > 0 ? model.percentage : null,
                done: Number(d?.processedBytes ?? 0), total: Number(d?.totalBytes ?? 0), speed: phase === "running" ? Number(d?.speed ?? 0) : 0,
                left: phase === "running" && d?.speed > 0 && d.totalBytes > d.processedBytes ? Math.round((d.totalBytes - d.processedBytes) / d.speed) : null,
                note: phase === "failed" ? String(d?.text ?? "") : "", can_pause: model.suspendable === true, can_cancel: model.killable === true
            })
            onInfoChanged: desk.dirty = true
        }
        onObjectAdded: desk.dirty = true
        onObjectRemoved: (i, o) => {
            if (o && (o.phase === "running" || o.phase === "paused")) desk.ended.push(Object.assign({}, o.info, { phase: (o.info.percent ?? 100) >= 95 ? "done" : "failed" }))
            desk.dirty = true
        }
    }
    function last(url) { const p = String(url ?? "").split("/").filter(x => x); return p.length ? decodeURIComponent(p[p.length - 1]) : "" }
    function name(m, d) {
        const files = Number(d?.totalFiles ?? 0)
        if (files > 1) return (m.summary || "Copying") + " (" + files + " files)"
        return last(d?.descriptionValue1) || last(d?.effectiveDestUrl) || last(d?.destUrl) || m.summary || "Something"
    }
    function tell() {
        dirty = false
        const l = ended
        ended = []
        for (let i = 0; i < all.count; i++) { const o = all.objectAt(i); if (o && o.n) l.push(o.info) }
        link.told(l)
    }
    Timer { interval: 1000; repeat: true; triggeredOnStart: true; running: desk.dirty && desk.link.up; onTriggered: desk.tell() }
    Connections {
        target: desk.link
        function onUpChanged() { if (desk.link.up) desk.dirty = true }
        function onWanted(n, what) {
            for (let i = 0; i < all.count; i++) {
                const o = all.objectAt(i)
                if (!o || o.n !== n) continue
                const at = model.index(o.index, 0)
                if (what === "pause") model.suspendJob(at)
                else if (what === "resume") model.resumeJob(at)
                else if (what === "cancel") model.killJob(at)
            }
        }
    }
}
