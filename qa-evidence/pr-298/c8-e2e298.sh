#!/bin/bash
# qa t_b3f917c6 / PR #298 criterion 8 e2e:
# real workspace + real shell session + out-of-band kill + `workspace archive`.
set -u
BIN="$1"; LABEL="$2"
E2E="$HOME/qa-review/e2e-$LABEL"
rm -rf "$E2E"; mkdir -p "$E2E"/{data,config,state,cache,repo}
export XDG_DATA_HOME="$E2E/data" XDG_CONFIG_HOME="$E2E/config"
export XDG_STATE_HOME="$E2E/state" XDG_CACHE_HOME="$E2E/cache"
export ARCHDUCTOR_NO_UPDATE_NOTICE=1
# A long-lived $SHELL so the session process survives until *I* kill it.
# `platform::shell_program()` honours $SHELL, so this is a real archductor
# shell session, not a stub: an unmodified `$SHELL` with no tty exits on EOF
# immediately and would kill itself before the out-of-band kill could land.
mkdir -p "$E2E/bin"
printf '#!/bin/sh\nexec /bin/sleep 900\n' > "$E2E/bin/qa-shell"
chmod +x "$E2E/bin/qa-shell"
export SHELL="$E2E/bin/qa-shell"

cd "$E2E/repo" || exit 1
git init -q -b main . 2>&1 | tail -1
git config user.email qa@example.com; git config user.name qa
echo hello > README.md; git add -A; git commit -qm initial

echo "################ LABEL=$LABEL  BIN=$BIN"
echo "### git sha of the tree this binary was built from"
git -C "$(dirname "$BIN")/../.." rev-parse HEAD 2>/dev/null

echo "### repo add"
"$BIN" repo add "$E2E/repo" --name e2erepo --default-branch main --workspace-parent "$E2E/worktrees" 2>&1 | tail -5

echo "### workspace create"
"$BIN" workspace create e2erepo --name staleship --branch qa/stale-pid-e2e 2>&1 | tail -8

echo "### session start --kind shell"
timeout 60 "$BIN" session start staleship --kind shell 2>&1 | tail -8

DB="$E2E/data/archductor/archductor.db"
echo "### processes rows"
sqlite3 "$DB" "select id,kind,pid,status,exit_code from processes;"
PID=$(sqlite3 "$DB" "select pid from processes where status='running' order by id limit 1;")
echo "### session pid = $PID ; live process BEFORE the kill:"
ps -o pid=,ppid=,stat=,args= -p "$PID" 2>&1 | head -3
if ! ps -p "$PID" >/dev/null 2>&1; then echo "!!! session pid already gone, kill cannot land"; fi

echo "### OUT-OF-BAND kill -9 $PID  (simulates OOM / external kill / reboot)"
kill -9 "$PID"
for _ in $(seq 1 120); do
  ps -axo pid= | tr -d ' ' | grep -qx "$PID" || break
  sleep 0.5
done
echo "### pid rows left in 'ps -axo pid=,stat=' (0 = fully absent, the bug's precondition):"
ps -axo pid=,stat= | awk -v p="$PID" '$1==p {print "  still there: "$0}' | head -3
echo "  count = $(ps -axo pid= | tr -d ' ' | grep -cx "$PID")"

echo "### row STILL says running (the reaper has not flipped it yet):"
sqlite3 "$DB" "select id,kind,pid,status,exit_code from processes;"

echo "### >>> archductor workspace archive staleship"
S=$(date -u +%s.%N)
set +e
OUT=$("$BIN" workspace archive staleship 2>&1); RC=$?
set -e
E=$(date -u +%s.%N)
echo "$OUT" | tail -20
echo "### EXIT CODE = $RC   elapsed = $(awk -v a="$S" -v b="$E" "BEGIN{printf \"%.3f\", b-a}")s"

echo "### workspaces + processes rows AFTER archive"
sqlite3 "$DB" "select name,archived_at from workspaces;" 2>/dev/null \
  || sqlite3 "$DB" ".schema workspaces" | head -20
sqlite3 "$DB" "select id,kind,pid,status,exit_code,ended_at from processes;"
echo "################ END LABEL=$LABEL"
