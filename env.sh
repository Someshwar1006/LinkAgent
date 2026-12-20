# Source this before building:  . ./env.sh
# Every toolchain, cache and temp file then stays inside this folder.
# The values it replaces are kept in LINKAGENT_SAVED_* so that apps opened by
# the agent get your normal environment back, not this one.
if [ -n "${BASH_SOURCE:-}" ]; then _la_self="${BASH_SOURCE[0]}"
elif [ -n "${ZSH_VERSION:-}" ]; then eval '_la_self="${(%):-%x}"'
else _la_self="./env.sh"; fi
LINKAGENT_ROOT="$(cd "$(dirname "$_la_self")" && pwd)"; export LINKAGENT_ROOT
_la_tc="$LINKAGENT_ROOT/.toolchain"
if [ -z "${LINKAGENT_ENV:-}" ]; then
  export LINKAGENT_SAVED_TMPDIR="${TMPDIR:-}"
  export LINKAGENT_SAVED_XDG_CONFIG_HOME="${XDG_CONFIG_HOME:-}"
  export LINKAGENT_SAVED_XDG_DATA_HOME="${XDG_DATA_HOME:-}"
  export LINKAGENT_SAVED_XDG_CACHE_HOME="${XDG_CACHE_HOME:-}"
  export LINKAGENT_SAVED_PATH="$PATH"
  export LINKAGENT_ENV=1
fi
export CARGO_HOME="$_la_tc/cargo" RUSTUP_HOME="$_la_tc/rustup"
export GRADLE_USER_HOME="$_la_tc/gradle"
export ANDROID_HOME="$_la_tc/android-sdk" ANDROID_SDK_ROOT="$_la_tc/android-sdk"
export ANDROID_USER_HOME="$_la_tc/android-user"
export JAVA_HOME="$_la_tc/jdk"
export npm_config_cache="$_la_tc/npm" npm_config_userconfig="$_la_tc/npmrc" npm_config_update_notifier=false
export WRANGLER_SEND_METRICS=false
export TMPDIR="$_la_tc/tmp"
export XDG_CONFIG_HOME="$_la_tc/xdg/config" XDG_DATA_HOME="$_la_tc/xdg/data" XDG_CACHE_HOME="$_la_tc/xdg/cache"
export PATH="$CARGO_HOME/bin:$JAVA_HOME/bin:$ANDROID_HOME/platform-tools:$_la_tc/node/bin:$LINKAGENT_SAVED_PATH"
mkdir -p "$TMPDIR" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_CACHE_HOME"
unset _la_self _la_tc
