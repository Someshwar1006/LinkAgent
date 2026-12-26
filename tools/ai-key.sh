#!/bin/bash
# Asks for your free Gemini key, checks it with Google and keeps it in .env.local, readable only by you.
# With "backup" it is the second key, for when Google's limit for the first one is used up.
# What you paste is not shown and does not land in the shell's history. Run it again to change the key.
set -euo pipefail
cd "$(dirname "$0")/.."
name=GEMINI_API_KEY; [ "${1:-}" != backup ] || name=GEMINI_API_KEY_BACKUP
echo "Make a free key at https://aistudio.google.com/api-keys and copy it."
read -rsp "Paste it here (nothing will show) and press Enter: " key; echo
key="${key//[[:space:]]/}"
[[ "$key" =~ ^[A-Za-z0-9._-]{20,}$ ]] || { echo "That does not look like a key. Nothing was changed."; exit 1; }
# The key goes through a pipe, so that other programs cannot see it in the list of processes. Listing models is free.
code=$(printf 'header = "x-goog-api-key: %s"\n' "$key" | curl -s -m 20 -o /dev/null -w '%{http_code}' --config - \
  'https://generativelanguage.googleapis.com/v1beta/models?pageSize=1') || code=000
case "$code" in
  200) ;;
  400 | 401 | 403) echo "Google did not accept this key ($code). Nothing was changed."; exit 1 ;;
  *) echo "Google could not be asked just now ($code). The key is saved anyway." ;;
esac
umask 077
file=$(readlink -f .env.local)  # LinkAgent may live elsewhere, with a link here
new="$file.$$"; trap 'rm -f "$new"' EXIT
{ [ ! -f .env.local ] || grep -vE "^[[:space:]]*(export +)?$name[[:space:]]*=" .env.local || true; printf '%s=%s\n' "$name" "$key"; } > "$new"
mv -f "$new" "$file"
echo "Saved. LinkAgent uses it from now on."
