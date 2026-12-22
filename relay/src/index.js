// LinkAgent relay: passes sealed messages between a laptop and its phones, and wakes a sleeping phone.
// It sees who talks to whom and when. It cannot read a message: only the two devices have the keys.
import { DurableObject } from "cloudflare:workers";

const MAX_BODY = 64 * 1024;
const MAX_WAITING = 200; // stored messages per recipient
const MAX_TTL_TO_LAPTOP = 86400; // reminder changes; commands carry their own shorter limit inside
const MAX_TTL_TO_PHONE = 7 * 86400;
const MAX_WAIT = 25;
const PUSH = "https://fcm.googleapis.com/fcm/send/";

const reply = (status, text) => new Response(text, { status });
const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
const sha256 = async (s) => hex(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(s)));
const bearer = (req) => (req.headers.get("Authorization") || "").replace(/^Bearer /, "");
const b64url = (b) => btoa(String.fromCharCode(...new Uint8Array(b))).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");

export default {
  async fetch(req, env) {
    const url = new URL(req.url);
    if (url.pathname === "/v1/push-key") {
      const { x, y } = JSON.parse(env.VAPID);
      const raw = (s) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
      return new Response(b64url(new Uint8Array([4, ...raw(x), ...raw(y)])));
    }
    const m = url.pathname.match(/^\/v1\/room\/([0-9a-f]{12})\/(laptop|mail|push)$/);
    if (!m) return reply(404, "not found");
    const [, room, what] = m;
    if (what === "laptop") {
      // Comparing hashes keeps the time taken independent of the key.
      if ((await sha256(bearer(req))) !== (await sha256(env.RELAY_KEY))) return reply(401, "wrong relay key");
      if (req.headers.get("Upgrade") !== "websocket") return reply(426, "websocket only");
    } else {
      if (req.method !== "POST") return reply(405, "POST only");
      if (!/^[0-9a-f]{12}$/.test(req.headers.get("X-Device") || "") || bearer(req).length !== 64) return reply(401, "unknown device");
      if (Number(req.headers.get("Content-Length") || 0) > MAX_BODY) return reply(413, "too large");
    }
    return env.ROOMS.get(env.ROOMS.idFromName(room)).fetch(req);
  },
};

export class Room extends DurableObject {
  constructor(ctx, env) {
    super(ctx, env);
    this.sql = ctx.storage.sql;
    this.waiters = new Map(); // phone id -> function that ends its wait
    // Answered without waking the room, so an idle laptop costs nothing.
    ctx.setWebSocketAutoResponse(new WebSocketRequestResponsePair("ping", "pong"));
  }

  tables() {
    this.sql.exec("CREATE TABLE IF NOT EXISTS devices (id TEXT PRIMARY KEY, token TEXT NOT NULL, push TEXT)");
    this.sql.exec("CREATE TABLE IF NOT EXISTS mail (seq INTEGER PRIMARY KEY AUTOINCREMENT, dest TEXT, src TEXT, exp INTEGER, body BLOB)");
  }

  async fetch(req) {
    const url = new URL(req.url);
    if (url.pathname.endsWith("/laptop")) {
      this.tables();
      for (const old of this.laptop()) old.close(4000, "replaced");
      const { 0: client, 1: server } = new WebSocketPair();
      this.ctx.acceptWebSocket(server);
      return new Response(null, { status: 101, webSocket: client });
    }
    const id = req.headers.get("X-Device");
    const token = await sha256(bearer(req));
    let device;
    try {
      device = this.sql.exec("SELECT token, push FROM devices WHERE id = ?", id).toArray()[0];
    } catch {
      // No tables: no laptop has ever opened this room.
    }
    if (!device || device.token !== token) return reply(401, "unknown device");
    const body = await req.arrayBuffer();
    if (body.byteLength > MAX_BODY) return reply(413, "too large");

    if (url.pathname.endsWith("/push")) {
      const endpoint = new TextDecoder().decode(body);
      if (!endpoint.startsWith(PUSH) || endpoint.length > 1000) return reply(400, "unsupported push service");
      this.sql.exec("UPDATE devices SET push = ? WHERE id = ?", endpoint, id);
      return reply(200, "ok");
    }

    const ack = Number(req.headers.get("X-Ack") || 0);
    if (ack > 0) this.sql.exec("DELETE FROM mail WHERE dest = ? AND seq <= ?", id, ack);
    if (body.byteLength) {
      const ttl = Math.min(Math.max(Number(req.headers.get("X-Ttl")) || 600, 1), MAX_TTL_TO_LAPTOP);
      const seq = await this.store("laptop", id, ttl, body);
      if (!seq) return reply(429, "mailbox full");
      for (const ws of this.laptop()) ws.send(this.frame(seq, id, body));
    }
    let mail = this.waiting(id);
    // Nobody is there to answer what was just sent, so say so at once.
    const pointless = body.byteLength > 0 && !this.laptop().length;
    const wait = pointless ? 0 : Math.min(Number(url.searchParams.get("wait")) || 0, MAX_WAIT);
    if (!mail.length && wait > 0) {
      this.waiters.get(id)?.();
      let stop;
      await new Promise((done) => {
        const timer = setTimeout(done, wait * 1000);
        stop = () => { clearTimeout(timer); done(); };
        this.waiters.set(id, stop);
      });
      if (this.waiters.get(id) === stop) this.waiters.delete(id);
      mail = this.waiting(id);
    }
    const parts = [];
    for (const m of mail) {
      const head = new DataView(new ArrayBuffer(12));
      head.setBigUint64(0, BigInt(m.seq));
      head.setUint32(8, m.body.byteLength);
      parts.push(head.buffer, m.body);
    }
    const online = this.laptop().length > 0;
    return new Response(new Blob(parts), { headers: { "X-Laptop": online ? "online" : "offline" } });
  }

  /** The laptop's open connection, if any. One that is closing would throw on send. */
  laptop() {
    return this.ctx.getWebSockets().filter((ws) => ws.readyState === WebSocket.OPEN);
  }

  waiting(dest) {
    return this.sql.exec("SELECT seq, src, body FROM mail WHERE dest = ? AND exp > ? ORDER BY seq LIMIT 50", dest, Date.now()).toArray();
  }

  async store(dest, src, ttl, body) {
    const now = Date.now();
    this.sql.exec("DELETE FROM mail WHERE exp <= ?", now);
    const { n } = this.sql.exec("SELECT COUNT(*) AS n FROM mail WHERE dest = ?", dest).one();
    if (n >= MAX_WAITING) return 0;
    const { seq } = this.sql.exec("INSERT INTO mail (dest, src, exp, body) VALUES (?, ?, ?, ?) RETURNING seq", dest, src, now + ttl * 1000, body).one();
    const due = now + ttl * 1000;
    const alarm = await this.ctx.storage.getAlarm();
    if (!alarm || alarm > due) await this.ctx.storage.setAlarm(due);
    return seq;
  }

  /** Removes expired messages even when nobody connects again. */
  async alarm() {
    this.sql.exec("DELETE FROM mail WHERE exp <= ?", Date.now());
    const { next } = this.sql.exec("SELECT MIN(exp) AS next FROM mail").one();
    if (next) await this.ctx.storage.setAlarm(next);
  }

  /** To the laptop: 8 bytes number, 6 bytes sender, sealed message. */
  frame(seq, src, body) {
    const f = new Uint8Array(14 + body.byteLength);
    new DataView(f.buffer).setBigUint64(0, BigInt(seq));
    for (let i = 0; i < 6; i++) f[8 + i] = parseInt(src.slice(2 * i, 2 * i + 2), 16);
    f.set(new Uint8Array(body), 14);
    return f;
  }

  async webSocketMessage(ws, data) {
    if (typeof data === "string") {
      // The laptop's list of phones replaces ours, so a revoked phone is locked out here too.
      const { devices } = JSON.parse(data);
      const keep = new Set(devices.map((d) => d.id));
      for (const { id } of this.sql.exec("SELECT id FROM devices").toArray()) {
        if (keep.has(id)) continue;
        this.sql.exec("DELETE FROM devices WHERE id = ?", id);
        this.sql.exec("DELETE FROM mail WHERE dest = ? OR src = ?", id, id);
        this.waiters.get(id)?.();
      }
      for (const { id, token } of devices) {
        this.sql.exec("INSERT INTO devices (id, token) VALUES (?, ?) ON CONFLICT (id) DO UPDATE SET token = excluded.token", id, token);
      }
      ws.send(`synced ${devices.length}`);
      for (const m of this.waiting("laptop")) ws.send(this.frame(m.seq, m.src, m.body));
      return;
    }
    const v = new DataView(data);
    if (v.getUint8(0) === 2) {
      this.sql.exec("DELETE FROM mail WHERE dest = 'laptop' AND seq = ?", Number(v.getBigUint64(1)));
    } else if (v.getUint8(0) === 1 && data.byteLength > 11 && data.byteLength <= MAX_BODY + 11) {
      // 1 byte kind, 6 bytes phone, 4 bytes seconds to keep it, sealed message
      const id = hex(data.slice(1, 7));
      const device = this.sql.exec("SELECT push FROM devices WHERE id = ?", id).toArray()[0];
      if (!device) return;
      const ttl = Math.min(Math.max(v.getUint32(7), 1), MAX_TTL_TO_PHONE);
      if (!(await this.store(id, "laptop", ttl, data.slice(11)))) return;
      const wake = this.waiters.get(id);
      if (wake) wake();
      else if (device.push) await this.push(id, device.push, ttl);
    }
  }

  async webSocketClose(ws, code) {
    try { ws.close(code === 1005 || code === 1006 ? 1000 : code); } catch { /* already closed */ }
  }

  /** Web Push (RFC 8030/8292). The content is one meaningless byte: "look in your mailbox". */
  async push(id, endpoint, ttl) {
    const jwk = JSON.parse(this.env.VAPID);
    const enc = (o) => b64url(new TextEncoder().encode(JSON.stringify(o)));
    const claims = `${enc({ typ: "JWT", alg: "ES256" })}.${enc({
      aud: new URL(endpoint).origin, exp: Math.floor(Date.now() / 1000) + 3600, sub: "https://linkagent.invalid",
    })}`;
    const key = await crypto.subtle.importKey("jwk", jwk, { name: "ECDSA", namedCurve: "P-256" }, false, ["sign"]);
    const sig = await crypto.subtle.sign({ name: "ECDSA", hash: "SHA-256" }, key, new TextEncoder().encode(claims));
    const raw = (s) => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), (c) => c.charCodeAt(0));
    const pub = b64url(new Uint8Array([4, ...raw(jwk.x), ...raw(jwk.y)]));
    const r = await fetch(endpoint, {
      method: "POST",
      headers: {
        Authorization: `vapid t=${claims}.${b64url(sig)}, k=${pub}`,
        TTL: String(ttl), Urgency: "high", "Content-Encoding": "aes128gcm", "Content-Type": "application/octet-stream",
      },
      body: new Uint8Array([1]),
    }).catch((e) => ({ status: 0, text: async () => String(e) }));
    if (r.status === 404 || r.status === 410) this.sql.exec("UPDATE devices SET push = NULL WHERE id = ?", id);
    if (r.status !== 201 && r.status !== 200) console.log("push failed", r.status, (await r.text()).slice(0, 200));
  }
}
