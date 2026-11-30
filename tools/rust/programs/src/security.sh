#!/bin/sh
LC_ALL=C
export LC_ALL
S='@STATE@'
N=security
printf '%s\n' "$*" >> "$S/$N.log"
armed() { [ -s "$S/$N.$1" ]; }
SEEN=''
TALKING=0
echoed() { if [ -f "$S/$N.echo" ]; then printf '%s\n' "$SEEN"; printf '%s\n' "$SEEN" >&2; fi; }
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
    echoed
    exit "$c"
  fi
  if armed "fail.$1"; then die "fail.$1"; fi
}
usage() { printf 'security: %s\n' "$1" >&2; exit 2; }
missing() { printf 'security: SecKeychainSearchCopyNext: The specified item could not be found in the keychain.\n' >&2; exit 44; }
present() { [ -s "$S/$N.item.$1.$2" ]; }
dispatch() {
  cmd=$1; shift
  svc=''; acct=''; key=''; upd=0; w=0
  while [ $# -gt 0 ]; do
    case "$1" in
      -s) [ $# -ge 2 ] || usage "option requires an argument -- s"; svc=$2; shift 2;;
      -a) [ $# -ge 2 ] || usage "option requires an argument -- a"; acct=$2; shift 2;;
      -U) upd=1; shift;;
      -w)
        if [ "$cmd" = add-generic-password ]; then
          [ $# -ge 2 ] || usage "option requires an argument -- w"
          key=$2; SEEN=$2; shift 2
        else w=1; shift; fi;;
      *) usage "unknown option $1";;
    esac
  done
  case "$cmd" in
    add-generic-password)
      [ -n "$svc" ] || usage "a service is required"
      before add
      if present "$svc" "$acct" && [ "$upd" -eq 0 ]; then
        printf 'security: SecKeychainItemCreateFromContent (<default>): The specified item already exists in the keychain.\n' >&2
        if [ "$TALKING" = 1 ]; then printf 'add-generic-password: returned -25299\n' >&2; fi
        return 45
      fi
      printf 'v%s' "$key" > "$S/$N.item.$svc.$acct"
      return 0;;
    find-generic-password)
      [ -n "$svc" ] || usage "a service is required"
      before find
      present "$svc" "$acct" || missing
      if [ "$w" -eq 1 ]; then
        f="$S/$N.item.$svc.$acct"
        raw=0
        if armed other; then f="$S/$N.other"; raw=1; fi
        k=''
        IFS= read -r k < "$f" || [ -n "$k" ]
        if [ "$raw" -eq 1 ]; then : > "$f"; else k=${k#v}; fi
        printf '%s\n' "$k"
      else
        printf 'keychain: "login"\nclass: "genp"\nattributes:\n    "acct"<blob>="%s"\n    "svce"<blob>="%s"\n' "$acct" "$svc"
      fi
      return 0;;
    delete-generic-password)
      [ -n "$svc" ] || usage "a service is required"
      before delete
      present "$svc" "$acct" || missing
      : > "$S/$N.item.$svc.$acct"
      printf 'keychain: "login"\nclass: "genp"\n'
      printf 'password has been deleted.\n' >&2
      return 0;;
    *) usage "unknown command \"$cmd\"";;
  esac
}
tokens() {
  l=$1; shift
  set --
  word=''; inword=0; inq=0
  while [ -n "$l" ]; do
    if [ "$inq" -eq 1 ]; then chunk=${l%%[\"\\]*}; else chunk=${l%%[\" \\]*}; fi
    if [ -n "$chunk" ]; then word=$word$chunk; inword=1; l=${l#"$chunk"}; continue; fi
    rest=${l#?}; c=${l%"$rest"}; l=$rest
    if [ "$inq" -eq 1 ]; then
      case "$c" in
        '\') rest=${l#?}; n=${l%"$rest"}; case "$n" in '\'|'"') l=$rest; word=$word$n;; *) word=$word'\';; esac;;
        '"') inq=0;;
      esac
    else
      case "$c" in
        '"') inq=1; inword=1;;
        ' ') if [ "$inword" -eq 1 ]; then set -- "$@" "$word"; word=''; inword=0; fi;;
        '\') ;;
      esac
    fi
  done
  if [ "$inword" -eq 1 ]; then set -- "$@" "$word"; fi
  if [ $# -gt 0 ]; then dispatch "$@"; return $?; fi
  return 0
}
if [ "$1" = -i ]; then
  TALKING=1
  while IFS= read -r line || [ -n "$line" ]; do
    SEEN=$line
    if [ "${#line}" -gt 4096 ]; then
      head=$(printf '%.4096s' "$line")
      tokens "$head"
      printf 'security: unknown command "%s"\n' "${line#"$head"}" >&2
      exit 1
    fi
    tokens "$line" || exit $?
  done
  exit 0
fi
dispatch "$@"
exit $?
