#!/bin/bash
# Puts the relay on your own free Cloudflare account and tells the agent about it. Run it again to update.
# The first time, a browser opens so you can sign in. The login is kept inside .toolchain/.
set -euo pipefail
cd "$(dirname "$0")/.."
. ./env.sh
[ -x relay/node_modules/.bin/wrangler ] && [ -x .toolchain/node/bin/node ] || tools/relay-setup.sh
export WRANGLER_HIDE_BANNER=true
w="$PWD/relay/node_modules/.bin/wrangler"
cd relay
# Opens the sign-in page in your own browser: env.sh points programs at settings inside this folder, and a browser started
# that way would know nothing of you.
mine() {
  (if [ -n "${LINKAGENT_SAVED_XDG_CONFIG_HOME:-}" ]; then export XDG_CONFIG_HOME="$LINKAGENT_SAVED_XDG_CONFIG_HOME"; else unset XDG_CONFIG_HOME; fi
   if [ -n "${LINKAGENT_SAVED_XDG_DATA_HOME:-}" ]; then export XDG_DATA_HOME="$LINKAGENT_SAVED_XDG_DATA_HOME"; else unset XDG_DATA_HOME; fi
   if [ -n "${LINKAGENT_SAVED_XDG_CACHE_HOME:-}" ]; then export XDG_CACHE_HOME="$LINKAGENT_SAVED_XDG_CACHE_HOME"; else unset XDG_CACHE_HOME; fi
   if [ -n "${LINKAGENT_SAVED_TMPDIR:-}" ]; then export TMPDIR="$LINKAGENT_SAVED_TMPDIR"; else unset TMPDIR; fi
   PATH="$LINKAGENT_SAVED_PATH" "${LINKAGENT_OPEN:-xdg-open}" "$1" >/dev/null 2>&1 &)
}
if "$w" whoami 2>&1 | grep -qi 'not authenticated'; then
  # Only what a small Worker needs. Without the list it asks for everything, billing included.
  "$w" login --browser=false --scopes account:read user:read workers:write workers_scripts:write 2>&1 | while IFS= read -r line; do
    printf '%s\n' "$line"
    if [[ "$line" =~ https://dash\.cloudflare\.com/oauth2/[^[:space:]]+ ]]; then mine "${BASH_REMATCH[0]}"; fi
  done
fi
# The secrets are made here and stay the same on every deploy.
if [ ! -f ../keys/relay.env ]; then (umask 077; mkdir -p ../keys; node ../tools/relay-keys.mjs > ../keys/relay.env); fi
out="$TMPDIR/deploy.$$.json"; trap 'rm -f "$out"' EXIT
WRANGLER_OUTPUT_FILE_PATH="$out" "$w" deploy --secrets-file ../keys/relay.env
url=$(node -e 'for (const l of require("fs").readFileSync(process.argv[1], "utf8").split("\n").filter(Boolean)) {
  const e = JSON.parse(l); if (e.type === "deploy") console.log((e.targets || []).find((t) => t.includes("workers.dev")) || ""); }' "$out")
[ -n "$url" ] || { echo "Deployed, but Cloudflare reported no workers.dev address."; exit 1; }
case "$url" in https://*) ;; *) url="https://$url" ;; esac
echo "Waiting for $url"
for _ in $(seq 30); do curl -fs -o /dev/null "$url/v1/push-key" && ok=1 && break; sleep 2; done
[ "${ok:-}" = 1 ] || { echo "It does not answer yet. New addresses can take a few minutes; run this again later."; exit 1; }
key=$(sed -n 's/^RELAY_KEY=//p' ../keys/relay.env)
(umask 077; mkdir -p ../data; printf '{"url":"%s","key":"%s"}\n' "$url" "$key" > ../data/relay.json)
echo "Done. Restart the agent:  ./linkagent stop; ./linkagent start"
echo "Then open the app once on your home Wi-Fi, so it learns about the relay."
