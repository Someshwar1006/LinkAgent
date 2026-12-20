// Prints fresh relay secrets as RELAY_KEY=... and VAPID=... lines.
const key = await crypto.subtle.generateKey({ name: "ECDSA", namedCurve: "P-256" }, true, ["sign"]);
const { kty, crv, x, y, d } = await crypto.subtle.exportKey("jwk", key.privateKey);
console.log(`RELAY_KEY=${Buffer.from(crypto.getRandomValues(new Uint8Array(32))).toString("hex")}`);
console.log(`VAPID=${JSON.stringify({ kty, crv, x, y, d })}`);
