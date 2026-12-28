#!/bin/sh
set -eu

seconds=60
name=AIUsageHUD
while [ $# -gt 0 ]; do
  case "$1" in
    -Seconds | --seconds) seconds=$2; shift 2 ;;
    -Name | --name) name=$2; shift 2 ;;
    *) echo "usage: $0 [--seconds N] [--name NAME]" >&2; exit 2 ;;
  esac
done
case "$seconds" in
  '' | *[!0-9]* | 0) echo "seconds must be a whole number of 1 or more" >&2; exit 2 ;;
esac

root=$(pgrep -x "$name" | head -n 1 || true)
if [ -z "$root" ]; then
  echo "$name is not running" >&2
  exit 1
fi

to_seconds() {
  awk '{
    t = $1; d = 0
    if (index(t, "-") > 0) { split(t, a, "-"); d = a[1]; t = a[2] }
    n = split(t, p, ":"); s = 0
    for (i = 1; i <= n; i++) s = s * 60 + p[i]
    printf "%.3f\n", s + d * 86400
  }'
}

tree() {
  ps -axo pid=,ppid=,etime=,comm= | awk -v root="$root" '
    { pid[NR] = $1; ppid[NR] = $2; et[NR] = $3; $1 = $2 = $3 = ""; comm[NR] = $0 }
    function secs(t,   d, a, p, n, i, s) {
      d = 0
      if (index(t, "-") > 0) { split(t, a, "-"); d = a[1]; t = a[2] }
      n = split(t, p, ":"); s = 0
      for (i = 1; i <= n; i++) s = s * 60 + p[i]
      return s + d * 86400
    }
    END {
      keep[root] = 1
      for (i = 1; i <= NR; i++) if (pid[i] == root) rootage = secs(et[i])
      changed = 1
      while (changed) {
        changed = 0
        for (i = 1; i <= NR; i++) if ((ppid[i] in keep) && !(pid[i] in keep)) { keep[pid[i]] = 1; changed = 1 }
      }
      for (i = 1; i <= NR; i++) {
        if (comm[i] ~ /com\.apple\.WebKit\./) {
          age = secs(et[i])
          if (age <= rootage && rootage - age <= 120) keep[pid[i]] = 1
        }
      }
      for (p in keep) print p
    }' | sort -n
}

cpu_of() {
  total=0
  for p in $1; do
    t=$(ps -o time= -p "$p" 2>/dev/null | to_seconds || true)
    [ -n "$t" ] && total=$(awk -v a="$total" -v b="$t" 'BEGIN { printf "%.3f", a + b }')
  done
  echo "$total"
}

footprint_mb() {
  out=$(footprint "$1" 2>/dev/null || true)
  mb=$(printf '%s\n' "$out" | awk '/Footprint:/ {
    for (i = 1; i <= NF; i++) if ($i == "Footprint:") { v = $(i + 1); u = $(i + 2) }
    if (u == "KB") v /= 1024; else if (u == "GB") v *= 1024; else if (u == "B" || u == "bytes") v /= 1048576
    printf "%.3f", v; exit
  }')
  if [ -z "$mb" ]; then
    mb=$(ps -o rss= -p "$1" 2>/dev/null | awk '{ printf "%.3f", $1 / 1024 }')
  fi
  echo "${mb:-0}"
}

pids_before=$(tree)
cpu_before=$(cpu_of "$pids_before")
start=$(date +%s)
sleep "$seconds"
elapsed=$(( $(date +%s) - start ))
[ "$elapsed" -gt 0 ] || elapsed=$seconds
pids=$(tree)
cpu_after=$(cpu_of "$pids")

memory=0
count=0
list=""
for p in $pids; do
  m=$(footprint_mb "$p")
  memory=$(awk -v a="$memory" -v b="$m" 'BEGIN { printf "%.3f", a + b }')
  count=$((count + 1))
  list="${list:+$list,}$p"
done

cores=$(sysctl -n hw.logicalcpu)
awk -v el="$elapsed" -v n="$count" -v ids="$list" -v mem="$memory" -v c0="$cpu_before" -v c1="$cpu_after" -v cores="$cores" 'BEGIN {
  cpu = c1 - c0; if (cpu < 0) cpu = 0
  printf "{\"platform\":\"macos\",\"seconds\":%.1f,\"processes\":%d,\"pids\":[%s],\"memoryMetric\":\"phys-footprint\",\"memoryMB\":%.1f,\"cpuPercentAllCores\":%.3f,\"cpuPercentOneCore\":%.3f,\"logicalCores\":%d}\n",
    el, n, ids, mem, cpu / el / cores * 100, cpu / el * 100, cores
}'
