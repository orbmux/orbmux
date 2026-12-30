#!/bin/sh
# Run with sh demo.sh board or sh demo.sh full. Each run keeps its own profile.
set -eu
case "${1-}" in
    board|full) ;;
    *) echo 'Use sh demo.sh board or sh demo.sh full' >&2; exit 2 ;;
esac
umask 077
root=$(mktemp -d "${TMPDIR:-/tmp}/orbmux-demo.XXXXXXXX")
root=$(CDPATH= cd "$root" && pwd -P)
printf 'Demo directory %s\n' "$root"

# Only these three local repositories can answer a Git request.
cat > "$root/ssh" <<'SH'
set -eu
for request do :; done
case "$request" in
    "git-upload-pack '/bob/base.git'") repo=bob/base ;;
    "git-upload-pack '/team/kanban.git'") repo=team/kanban ;;
    "git-upload-pack '/alice/setup.git'") repo=alice/setup ;;
    *) exit 1 ;;
esac
printf '%s\n' "$repo" >> "$HOME/fetches"
exec git upload-pack "$HOME/repos/$repo/.git"
SH

demo_env() {
    env -i PATH="$PATH" HOME="$root" TMPDIR="$root" \
        XDG_CONFIG_HOME="$root/config" XDG_DATA_HOME="$root/data" XDG_STATE_HOME="$root/state" \
        GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null GIT_ALLOW_PROTOCOL=ssh \
        GIT_SSH_VARIANT=ssh GIT_SSH_COMMAND='sh "$HOME/ssh"' GIT_CONFIG_COUNT=1 \
        GIT_CONFIG_KEY_0=url.ssh://git@fixture/.insteadOf GIT_CONFIG_VALUE_0=https://github.com/ "$@"
}
demo_commit() {
    demo_env git -C "$1" init -q -b main --template=
    demo_env git -C "$1" add .
    demo_env git -C "$1" -c user.name=Author -c user.email=author@example.invalid commit -qm Demo
}
demo_plug() {
    demo_env "${ORBMUX_BIN:-orbmux}" plug "$@"
}

base="$root/repos/bob/base"
board="$root/repos/team/kanban"
mkdir -p "$base/lua" "$board/lua"
echo 'return function(title) return title .. " loaded" end' > "$base/lua/helper.lua"
cat > "$board/lua/kanban.lua" <<'LUA'
local helper = require("helper")
return { setup = function(opts)
  orb.command("Kanban", function()
    orb.ui.threads({ title = helper(opts.title), filter = function() return true end })
  end)
end }
LUA
demo_commit "$base"
demo_commit "$board"

if [ "$1" = board ]; then
    files="$root/config/orbmux/lua/plugins"
    mkdir -p "$files"
    demo_plug distribution-example board > "$files/kanban.lua"
    demo_plug install
else
    setup="$root/repos/alice/setup"
    mkdir -p "$setup/lua/plugins"
    demo_plug distribution-example init > "$setup/init.lua"
    demo_plug distribution-example board > "$setup/lua/plugins/kanban.lua"
    demo_commit "$setup"
    demo_plug install-distribution alice/setup
fi
demo_plug explain kanban
printf 'Inspect %s/config/orbmux and %s/fetches\n' "$root" "$root"
