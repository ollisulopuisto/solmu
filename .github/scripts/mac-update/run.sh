#!/bin/bash
# A whole update on a real Mac: installs the released version $1, lets it
# download the latest release, presses its own buttons and waits for the new
# version to start. Everything it reads is made up; the "Server" is a second
# sshd on this machine that forwards nothing.
set -uo pipefail
shopt -s dotglob
old="$1"
new="$2"
# "plain", "unreachable" (the Server does not answer the new version) or
# "shared" (the user's ssh keeps connections open for the next command).
case="${3:-plain}"
# "app": the app downloads the latest release. "helper": install a release that
# is not the latest yet.
via="${4:-app}"
repo="${GITHUB_REPOSITORY:-ollisulopuisto/solmu}"
here="$(cd "$(dirname "$0")" && pwd)"
out="${OUT:-$PWD/mac-update}"
mkdir -p "$out"
app=/Applications/Solmu.app
profile="$HOME/.zapfast-beeper-prototype"
stamp() { date '+%H:%M:%S'; }
say() { echo "$(stamp) $*" | tee -a "$out/steps.txt"; }
version() { /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist" 2>/dev/null; }

# --- the Server the launcher asks for its connection
ssh_dir="$out/../mac-update-ssh"
mkdir -p "$ssh_dir" "$HOME/.ssh" "$HOME/.local/bin"
chmod 700 "$HOME/.ssh"
ssh-keygen -q -t ed25519 -N '' -f "$ssh_dir/host"
ssh-keygen -q -t ed25519 -N '' -f "$ssh_dir/user"
cat "$ssh_dir/user.pub" >> "$HOME/.ssh/authorized_keys"
chmod 600 "$HOME/.ssh/authorized_keys"
cat > "$ssh_dir/sshd_config" <<C
Port 2222
ListenAddress 127.0.0.1
HostKey $ssh_dir/host
PidFile $ssh_dir/pid
AuthorizedKeysFile $HOME/.ssh/authorized_keys
StrictModes no
UsePAM no
PasswordAuthentication no
PermitOpen none
C
/usr/sbin/sshd -f "$ssh_dir/sshd_config" -E "$out/sshd.log" || say "sshd did not start"
cat >> "$HOME/.ssh/config" <<C
Host made-up-server
  HostName 127.0.0.1
  Port 2222
  IdentityFile $ssh_dir/user
  HostKeyAlias made-up-server
C
echo "made-up-server $(cut -d' ' -f1,2 "$ssh_dir/host.pub")" >> "$HOME/.ssh/known_hosts"
[ "$case" = shared ] && cat >> "$HOME/.ssh/config" <<C
  ControlMaster auto
  ControlPath $HOME/.ssh/shared-%C
  ControlPersist 10m
C
[ "$case" = unreachable ] && touch "$ssh_dir/unreachable"
cat > "$HOME/.local/bin/zapfast-beeper-target" <<C
#!/bin/sh
[ -f "$ssh_dir/unreachable" ] && ls /Applications/.solmu-update-*/ready >/dev/null 2>&1 && exit 1
C
cat >> "$HOME/.local/bin/zapfast-beeper-target" <<'C'
echo '{"success":true,"data":{"id":"server","baseURL":"http://127.0.0.1:23374","auth":{"accessToken":"made-up"}}}'
C
chmod +x "$HOME/.local/bin/zapfast-beeper-target"
mkdir -p "$profile/config"
touch "$profile/scheduler-install-declined"
echo "{\"host\":\"made-up-server\",\"user\":\"$USER\",\"allowWrites\":false}" > "$profile/launcher.json"
echo '{"check_for_updates":true,"download_updates_automatically":true}' > "$profile/config/settings.json"
ssh -o BatchMode=yes "$USER@made-up-server" true && say "the made-up server answers" || say "the made-up server does not answer"

# The app asks GitHub without an account, and this machine's address shares
# its 60 questions an hour with others.
left="$(curl -s https://api.github.com/rate_limit | python3 -c 'import json,sys; print(json.load(sys.stdin)["resources"]["core"]["remaining"])')"
say "questions left to GitHub: $left"
[ "$via" = helper ] || [ "${left:-0}" -ge 5 ] || { say "too few to try an update"; exit 75; }

# --- the old version, as a person installs it
curl -fsSL -o "$out/../old.dmg" "https://github.com/$repo/releases/download/v$old/solmu-v$old-macos-arm64.dmg" || exit 1
mkdir -p "$out/../old-image"
hdiutil attach "$out/../old.dmg" -readonly -nobrowse -mountpoint "$out/../old-image" >/dev/null
ditto "$out/../old-image/Solmu.app" "$app"
hdiutil detach "$out/../old-image" >/dev/null
say "installed $(version)"
swiftc -O -o "$out/../press" "$here/press.swift" || exit 1
press="$out/../press"
client() { pgrep -x solmu-client | head -1; }

# Keeps a copy of what the updater writes, which a later start removes, and
# every change in which programs run.
(
    last=""
    while :; do
        for folder in /Applications/.solmu-update-*; do
            [ -d "$folder" ] || continue
            keep="$out/staging/$(basename "$folder")"
            mkdir -p "$keep"
            for file in helper.log result.txt handoff.json ready started; do
                [ -f "$folder/$file" ] && cp "$folder/$file" "$keep/" 2>/dev/null
            done
            ls -la "$folder" > "$keep/listing.txt" 2>/dev/null
        done
        now="$(ps -axo pid,ppid,command | grep -i '[s]olmu\|[m]ade-up-server\|[h]diutil\|[d]itto\|[s]pctl\|[c]odesign' | grep -v 'mac-update/run.sh\|/press \|CodeSigningHelper' | cut -c1-230)"
        if [ "$now" != "$last" ]; then
            { echo "== $(stamp)"; echo "$now"; } >> "$out/programs.txt"
            last="$now"
        fi
        sleep 0.2
    done
) &
watcher=$!

started="$(date '+%Y-%m-%d %H:%M:%S')"
open "$app"
for _ in $(seq 60); do [ -n "$(client)" ] && break; sleep 1; done
say "client $(client)"
sleep 10
screencapture -x "$out/1-started.png"

wait_press() { # name, seconds
    for _ in $(seq "$2"); do
        pid="$(client)"
        if [ -n "$pid" ] && "$press" "$pid" press "$1"; then say "pressed $1"; return 0; fi
        sleep 1
    done
    say "never found $1"
    "$press" "$(client)" dump > "$out/controls-$(echo "$1" | tr ' ' -).txt" 2>&1
    screencapture -x "$out/missing-$(echo "$1" | tr ' ' -).png"
    return 1
}
wait_for_result() {
    for i in $(seq 100); do
        sleep 1
        [ $((i % 20)) = 0 ] && screencapture -x "$out/3-after-$i.png"
        if ls "$out"/staging/*/result.txt >/dev/null 2>&1; then break; fi
    done
    sleep 5
    screencapture -x "$out/4-end.png"
    say "installed $(version), client $(client)"
    say "result: $(cat "$out"/staging/*/result.txt 2>/dev/null)"
}

# The release is out: the old version downloads it, through its own buttons.
through_the_app() {
    wait_press "Skip for now" 30
    wait_press "Check for Updates…" 30 || return
    sleep 2
    screencapture -x "$out/2-dialog.png"
    wait_press "Restart to update" 60 || return
    wait_for_result
}

# The release is not out yet: its image is put where the old version would
# have downloaded it, and the old version's own helper installs it.
through_the_helper() {
    folder="/Applications/.solmu-update-$(openssl rand -hex 8)"
    mkdir -m 700 "$folder"
    image="solmu-v$new-macos-arm64.dmg"
    curl -fsSL -o "$folder/$image" "https://github.com/$repo/releases/download/v$new/$image" || return
    ditto "$app" "$folder/helper.app"
    python3 - "$folder" "$image" "$new" "$(client)" "$(shasum -a 256 "$folder/$image" | cut -d' ' -f1)" <<'P'
import json, sys
folder, image, version, parent, digest = sys.argv[1:]
json.dump({
    "prepared": {
        "installation": {"executable": "/Applications/Solmu.app/Contents/MacOS/solmu-client", "kind": "MacBundle"},
        "directory": folder, "payload": f"{folder}/{image}", "sha256": digest, "version": version,
    },
    "parent": int(parent), "arguments": [],
}, open(f"{folder}/handoff.json", "w"))
P
    (cd "$folder" && ./helper.app/Contents/MacOS/solmu-client --apply-update "$folder/handoff.json" > helper.log 2>&1) &
    for _ in $(seq 100); do [ -f "$folder/ready" ] && break; sleep 0.1; done
    say "the helper is waiting: $(ls "$folder/ready" 2>&1)"
    SOLMU_PROFILE_ROOT="$profile" "$app/Contents/MacOS/solmu-client" quit
    wait_for_result
}

if [ "$via" = app ]; then through_the_app; else through_the_helper; fi
result=1
if [ "$(version)" = "$new" ] && grep -q "Updated to $new" "$out"/staging/*/result.txt; then
    if [ "$case" = unreachable ]; then
        # Solmu is open without the Server, and connects once it answers.
        opened="$(client)"
        say "no Server yet: client $opened"
        before="$(grep -c 'launcher tunnel opened' "$profile/dock-diagnostic.log")"
        rm -f "$ssh_dir/unreachable"
        for _ in $(seq 60); do
            [ "$(grep -c 'launcher tunnel opened' "$profile/dock-diagnostic.log")" -gt "$before" ] && connected=1 && break
            sleep 1
        done
        say "the Server answers again: client $(client), connected ${connected:-0}"
        [ -n "$opened" ] && [ "$(client)" = "$opened" ] && [ -n "${connected:-}" ] && result=0
    elif [ -n "$(client)" ]; then
        result=0
    fi
fi
kill "$watcher"
log show --start "$started" --info --style compact --predicate 'process CONTAINS "solmu" OR process == "syspolicyd" OR process == "hdiutil"' 2>/dev/null | cut -c1-300 | tail -4000 > "$out/system.log"
cp "$profile"/dock-diagnostic.log "$out/" 2>/dev/null
find "$profile" -name '*.log*' -size -2000k -exec cp {} "$out/" \; 2>/dev/null
find "$profile" -type f | head -60 > "$out/profile-files.txt"
say "finished with $result"
cat "$out"/staging/*/helper.log 2>/dev/null
exit "$result"
