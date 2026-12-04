#!/bin/sh
me=$0
if [ "$1" = "-v" ]; then
    printf '%s\n' "$#" > "$me.vargs"
    for argument; do printf '%s\n' "$argument" >> "$me.vargs"; done
    line="pdftotext version 26.11.0"
    [ -f "$me.version" ] && IFS= read -r line < "$me.version"
    code=0
    [ -f "$me.vcode" ] && read -r code < "$me.vcode"
    printf '%s\n' "$line" >&2
    echo "copyright line" >&2
    exit "$code"
fi
printf '%s\n' "$#" > "$me.args"
for argument; do printf '%s\n' "$argument" >> "$me.args"; done
mode=ok
[ -f "$me.mode" ] && read -r mode < "$me.mode"
case "$mode" in
ok)
    : > "$me.input"
    while IFS= read -r line; do
        printf '%s\n' "$line" >> "$me.input"
    done
    [ -n "$line" ] && printf '%s' "$line" >> "$me.input"
    case " $* " in
    *" -layout "*)
        echo "left one      right one"
        echo "left two      right two"
        ;;
    *)
        echo "left one"
        echo "left two"
        echo "right one"
        echo "right two"
        ;;
    esac
    echo "the program's own words" >&2
    exit 0
    ;;
fails)
    echo "the program's own failure" >&2
    exit 1
    ;;
waits)
    (
        exec 3> "$me.held"
        printf x >&3
        read -r wait < "$me.never"
    ) &
    read -r wait < "$me.never"
    ;;
floods)
    n=0
    while [ "$n" -lt 64 ]; do
        printf '%s\n' "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx"
        n=$((n + 1))
    done
    ;;
floods-err)
    n=0
    while [ "$n" -lt 64 ]; do
        printf '%s\n' "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx" >&2
        n=$((n + 1))
    done
    ;;
silent)
    exit 0
    ;;
signals)
    kill -KILL $$
    ;;
esac
