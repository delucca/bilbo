#!/bin/sh
S='@STATE@'
N=secret-tool
printf '%s\n' "$*" >> "$S/$N.log"
NL='
'
armed() { [ -s "$S/$N.$1" ]; }
die() {
  { read -r how; read -r text; read -r once; } < "$S/$N.$1"
  if [ "$once" = once ]; then : > "$S/$N.$1"; fi
  case "$how" in
    exit) printf '%s\n' "$text" >&2; exit 1;;
    signal) kill -9 $$;;
    hang) : > "$S/$N.hung"; while :; do :; done;;
  esac
}
before() {
  if armed "code.$1"; then
    { read -r c; read -r spent; } < "$S/$N.code.$1"
    if [ "$spent" = once ]; then : > "$S/$N.code.$1"; fi
    if [ -f "$S/$N.echo" ]; then printf '%s' "$SEEN"; printf '%s' "$SEEN" >&2; fi
    exit "$c"
  fi
  if armed "fail.$1"; then die "fail.$1"; fi
}
SEEN=''
mode() { m=''; if [ -f "$S/$N.mode" ]; then read -r m < "$S/$N.mode"; fi; printf '%s' "$m"; }
bus() {
  if [ "$(mode)" = nobus ]; then printf 'secret-tool: Could not connect: No such file or directory\n' >&2; exit 1; fi
}
pairs() {
  [ "$1" = service ] && [ "$3" = account ] && [ $# -eq 4 ] || { printf 'secret-tool: unknown arguments: %s\n' "$*" >&2; exit 2; }
  svc=$2; acct=$4
}
slurp() {
  data=''; l=''
  while IFS= read -r l; do data=$data$l$NL; l=''; done
  if [ -n "$l" ]; then data=$data$l; fi
}
present() { [ -s "$S/$N.item.$1.$2" ]; }
cmd=$1
[ $# -gt 0 ] && shift
case "$cmd" in
  store)
    case "$1" in --label=*) shift;; *) printf 'secret-tool: a label is required\n' >&2; exit 2;; esac
    pairs "$@"
    slurp
    SEEN=$data
    bus
    before store
    case "$(mode)" in
      locked) printf 'secret-tool: Cannot create an item in a locked collection\n' >&2; exit 1;;
      nokeyring) printf 'secret-tool: Object does not exist at path “/org/freedesktop/secrets/collection/login”\n' >&2; exit 1;;
    esac
    printf 'v%s' "$data" > "$S/$N.item.$svc.$acct"
    exit 0;;
  lookup)
    pairs "$@"
    bus
    before lookup
    case "$(mode)" in locked|nokeyring) exit 1;; esac
    present "$svc" "$acct" || exit 1
    f="$S/$N.item.$svc.$acct"
    raw=0
    if armed other; then f="$S/$N.other"; raw=1; fi
    data=''; l=''
    while IFS= read -r l; do data=$data$l$NL; l=''; done < "$f"
    if [ -n "$l" ]; then data=$data$l; fi
    if [ "$raw" -eq 1 ]; then : > "$f"; else data=${data#v}; fi
    printf '%s' "$data"
    exit 0;;
  clear)
    pairs "$@"
    bus
    before clear
    present "$svc" "$acct" || exit 1
    : > "$S/$N.item.$svc.$acct"
    exit 0;;
  *)
    printf 'secret-tool: unknown command %s\n' "$cmd" >&2
    exit 1;;
esac
