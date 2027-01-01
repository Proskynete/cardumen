#!/usr/bin/env bash
# Check Cardumen against its performance budget: time to first frame, app memory
# and idle CPU, with a fixed 5-tab session outside any git repo. App memory is the
# physical footprint minus the window's drawables (IOSurface), which scale with the
# display's pixel density (~17 MB each at 2x for this window) and are printed apart.
# Opens a real window for ~16 s (it may take focus). Never touches your session.
set -euo pipefail

MAX_FIRST_FRAME_MS=300
MAX_RSS_MB=60
MAX_IDLE_CPU=0.5      # percent, mean over the samples
SETTLE_S=10
SAMPLES=5

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
cargo build --release --quiet

tmp="$(mktemp -d)"
pid=""
cleanup() {
  [ -n "$pid" ] && kill "$pid" 2>/dev/null && wait "$pid" 2>/dev/null || true
  rm -rf "$tmp"
}
trap cleanup EXIT

mkdir -p "$tmp"/{a,b,c,d,e,f}
pane() { printf '{"pane":{"cwd":"%s"}}' "$tmp/$1"; }
tab() { printf '{"name":"%s","focused":0,"root":%s}' "$1" "$2"; }
cat > "$tmp/session.json" <<JSON
{"version":1,"active":0,"sidebar":true,"panel":true,"tabs":[
$(tab uno "$(pane a)"),
$(tab dos "{\"split\":{\"dir\":\"right\",\"children\":[$(pane b),$(pane f)]}}"),
$(tab tres "$(pane c)"),
$(tab cuatro "$(pane d)"),
$(tab cinco "$(pane e)")
]}
JSON

# Start Cardumen and wait for its first frame; sets $pid and $first.
launch() {
  CARDUMEN_SESSION="$tmp/session.json" CARDUMEN_STARTUP_LOG=1 target/release/cardumen 2>"$tmp/stderr" &
  pid=$!
  first=""
  for _ in $(seq 100); do
    first="$(sed -n 's/^first frame: //p' "$tmp/stderr")"
    [ -n "$first" ] && return
    sleep 0.1
  done
  echo "no first frame after 10 s"; cat "$tmp/stderr"; exit 1
}

# Warm-up launch, not measured: the first run of a freshly built binary pays for
# macOS checking it and loading fonts cold (~0.5-1 s), which a daily launch does not.
launch
kill "$pid"; wait "$pid" 2>/dev/null || true
launch

# "<footprint KB> <IOSurface dirty KB>" from one vmmap summary.
memory_kb() {
  local kb
  kb=$(vmmap --summary "$pid" 2>/dev/null | awk '
    function kb(v,  u) { u = substr(v, length(v)); v += 0
      return u == "G" ? v * 1024 * 1024 : u == "M" ? v * 1024 : u == "K" ? v : v / 1024 }
    /^Physical footprint:/ { fp = kb($3) }
    /^IOSurface +[0-9]/ { surf = kb($4) }
    END { if (fp) print fp, surf + 0 }')
  [ -n "$kb" ] || { echo "vmmap could not read the process" >&2; exit 1; }
  echo "$kb"
}

sleep "$SETTLE_S"
app_max=0
surf_max=0
cpu_sum=0
for _ in $(seq "$SAMPLES"); do
  # Physical footprint (what Activity Monitor shows), not RSS: RSS swings with
  # shared and GPU-mapped pages and with memory pressure.
  read -r fp surf <<<"$(memory_kb)"
  app=$(echo "$fp - $surf" | bc -l)
  [ "$(echo "$app > $app_max" | bc -l)" = 1 ] && app_max=$app
  [ "$(echo "$surf > $surf_max" | bc -l)" = 1 ] && surf_max=$surf
  cpu_sum=$(echo "$cpu_sum + $(ps -o %cpu= -p "$pid")" | bc -l)
  sleep 1
done
app_mb=$(echo "scale=1; $app_max / 1024" | bc -l)
surf_mb=$(echo "scale=1; $surf_max / 1024" | bc -l)

# A hidden window has no frame to submit: memory must not grow while it waits
# (it once leaked ~800 MB/s). Needs permission to control System Events.
if ! osascript -e "tell application \"System Events\" to set visible of (first process whose unix id is $pid) to false" 2>/dev/null; then
  echo "· could not hide the window (allow your terminal to control System Events); 'oculta' is measured visible" >&2
fi
sleep 3
read -r fp surf <<<"$(memory_kb)"
hidden_mb=$(echo "scale=1; ($fp - $surf) / 1024" | bc -l)
cpu=$(echo "scale=2; $cpu_sum / $SAMPLES" | bc -l)

fail=0
check() { # name value limit unit
  if [ "$(echo "$2 > $3" | bc -l)" = 1 ]; then
    printf '✗ %-12s %8s %s  (límite %s)\n' "$1" "$2" "$4" "$3"; fail=1
  else
    printf '✓ %-12s %8s %s  (límite %s)\n' "$1" "$2" "$4" "$3"
  fi
}
check "primer frame" "$first" "$MAX_FIRST_FRAME_MS" ms
check "memoria app" "$app_mb" "$MAX_RSS_MB" MB
check "CPU reposo" "$cpu" "$MAX_IDLE_CPU" %
check "oculta" "$hidden_mb" "$MAX_RSS_MB" MB
printf '· %-12s %8s MB  (imágenes de la ventana, sin límite; dependen de la pantalla)\n' "superficies" "$surf_mb"
exit "$fail"
