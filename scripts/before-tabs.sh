#!/bin/sh
# Brings the home of a daemon that was set up before there were tabs over to what
# the daemon reads now: the step for it in docs/port/tabs.md, which says what is
# done and what comes before and after. It needs nothing of this repository.
#
#   sh scripts/before-tabs.sh
#
# MAYKR_CONFIG_DIR and MAYKR_STATE_DIR name a home that was moved.
# shellcheck disable=SC2016
set -eu
LC_ALL=C
export LC_ALL
config=${MAYKR_CONFIG_DIR:-$HOME/.config/maykr}
state=${MAYKR_STATE_DIR:-$HOME/.local/state/maykr}
while [ "${config%/}" != "$config" ]; do config=${config%/}; done
while [ "${state%/}" != "$state" ]; do state=${state%/}; done
before=$config.before-tabs
unfinished=$before.unfinished

stop() { echo "before-tabs: $1" >&2 && exit 1; }
by_hand() { echo "BY HAND: $1: $2"; }

[ -d "$config/projects" ] || stop "no Projects below $config"
[ ! -e "$before" ] || [ -e "$unfinished" ] ||
    stop "it ran already, and nothing was changed now: $before is there"
# Whoever holds this lock is a daemon that runs over this home.
lock=$state/maykrd.lock
if [ -e "$lock" ]; then
    if command -v lockf >/dev/null; then
        lockf -k -s -n -t 0 "$lock" true || stop "a daemon runs over $state: stop it first"
    elif command -v flock >/dev/null; then
        flock -n "$lock" true || stop "a daemon runs over $state: stop it first"
    fi
fi

# The copy, with the files that links lead to. It has its name once it is whole.
: >"$unfinished"
if [ ! -e "$before" ]; then
    rm -rf "$before.part"
    cp -RLp "$config" "$before.part"
    mv "$before.part" "$before"
fi

new=
trap '[ -z "$new" ] || rm -f "$new"' EXIT
trap 'exit 1' HUP INT TERM

# rewrite <file> <what to say> <program for awk>: the new text takes the place of
# the old one in one step, so a file is the old one or the new one at any time. It
# keeps its mode, and a link stays a link.
rewrite() {
    file=$1
    while [ -L "$file" ]; do
        to=$(readlink "$file")
        case $to in
        /*) file=$to ;;
        *) file=$(dirname "$file")/$to ;;
        esac
    done
    new=$file.before-tabs-new
    cp -p "$file" "$new"
    awk "$toml$3" "$file" >"$new"
    mv -f "$new" "$file"
    new=
    echo "changed: $1: $2"
}

# For awk: `key` is the key of a line and `table` the table it stands in. Both are
# empty where there is none, and inside a text of several lines, as a prompt is.
toml='
function scan(line,   i, c, three, quote) {
    for (i = 1; i <= length(line); i++) {
        c = substr(line, i, 1)
        three = substr(line, i, 3)
        if (text != "") {
            if (c == "\\" && text == "\"\"\"") i++
            else if (three == text) { text = ""; i += 2 }
        } else if (quote != "") {
            if (c == "\\" && quote == "\"") i++
            else if (c == quote) quote = ""
        } else if (c == "#") return
        else if (three == "\"\"\"" || three == "\047\047\047") { text = three; i += 2 }
        else if (c == "\"" || c == "\047") quote = c
    }
}
{
    inside = (text != "")
    scan($0)
    key = ""
    if (!inside && /^[ \t]*\[\[?[^][]*\]\]?[ \t\r]*(#.*)?$/) {
        table = $0
        sub(/\].*/, "", table)
        gsub(/[[ \t"\047]/, "", table)
    } else if (!inside && /^[^#]*=/) {
        key = $0
        sub(/=.*/, "", key)
        gsub(/[ \t"\047]/, "", key)
    }
}
'

# What a role file says: its old yolo, and whether it can have a table [open].
role='
table == "" && key == "yolo" {
    old = $0
    sub(/^[^=]*=/, "", old)
    sub(/#.*/, "", old)
    gsub(/[ \t\r"\047]/, "", old)
}
table == "" && key == "scope" && /=[ \t]*["\047]project["\047]/ { project = 1 }
table == "harness" || (table == "" && key ~ /^harness(\.|$)/) { runs = 1 }
table == "open" || (table == "" && key ~ /^open(\.|$)/) { open = 1 }
END { print (old == "" ? "none" : old), (open ? "open" : project && runs ? "can" : "cannot") }
'

# Takes the old line out, with the comment maykr shipped above it and no other.
without_old='
!inside && /^# A session of the UAC that the Slayer opens \(`maykr seat open`\) runs with/ { next }
!inside && /^# its harness off: it can do whatever the account it runs in can\. With "never"/ { next }
!inside && /^# the line, it asks the Slayer instead\. A session the daemon starts by itself/ { next }
table == "" && key == "yolo" { next }
{ print }
'

for file in "$config"/projects/*/roles/*.toml; do
    [ -f "$file" ] || continue
    said=$(awk "$toml$role" "$file")
    old=${said% *}
    can=${said##* }
    name=$(basename "$file" .toml)
    # The old word counts. Without one, what maykr ships counts.
    case $old:$name in
    opened:*) yolo=true was='yolo = "opened"' ;;
    never:*) yolo=false was='yolo = "never"' ;;
    none:uac) yolo=true was='no line yolo' ;;
    none:pm) yolo=false was='no line yolo' ;;
    none:*) continue ;;
    *) by_hand "$file" "its line yolo has a value no daemon took" && continue ;;
    esac
    if [ "$can" = can ]; then
        rewrite "$file" "[open] yolo = $yolo, was: $was" "$without_old
            END { print \"\\n[open]\\nyolo = $yolo\" }"
    elif [ "$old" != none ]; then
        rewrite "$file" "no [open], was: $was" "$without_old"
    fi
done

# What a configuration of the harness of before does not have.
claude=$config/harness/claude.toml
if [ -f "$claude" ]; then
    has=$(awk "$toml"'
        (table == "managed" || table == "fleeting") && key ~ /^statusLine(\.|$)/ { line = 1 }
        table ~ /^(managed|fleeting)\.statusLine(\.|$)/ { line = 1 }
        table == "" && key ~ /^(managed|fleeting)(\.|$)/ { line = "by hand" }
        table == "managed" { managed = 1 }
        table == "tiers" || (table == "" && key ~ /^tiers(\.|$)/) { tiers = 1 }
        table == "held" || (table == "" && key ~ /^held(\.|$)/) { held = 1 }
        END { print "/" (line ? line : managed ? "add" : "add all") "/" (tiers ? "" : "tiers") "/" (held ? "" : "held") "/" }
    ' "$claude")
    status='statusLine = { type = \"command\", command = \"maykr-statusline\" }'
    case $has in
    "/add/"*) rewrite "$claude" "statusLine" "{ print }
        table == \"managed\" && !done { print \"$status\"; done = 1 }" ;;
    "/add all/"*) rewrite "$claude" "[managed] with statusLine" "{ print }
        END { print \"\\n[managed]\\n$status\" }" ;;
    "/by hand/"*) by_hand "$claude" "see whether it has statusLine (docs/port/config.md)" ;;
    esac
    case $has in
    */tiers/*) rewrite "$claude" "[tiers]" '{ print }
        END { print "\n[tiers]\nflagship = \"opus\"\nbalanced = \"sonnet\"\nbudget = \"haiku\"" }' ;;
    esac
    case $has in
    */held/) rewrite "$claude" "[held]" '{ print }
        END {
            print "\n[held]\n\"vega 1.0\" = ["
            print "    \"statusLine\",\n    \"theme\",\n    \"outputStyle\",\n    \"includeCoAuthoredBy\","
            print "    \"autoCompactEnabled\",\n    \"cleanupPeriodDays\","
            print "    \"enabledPlugins.vega-hooks@vega-local\",\n    \"extraKnownMarketplaces.vega-local\",\n]"
            print "\"others\" = [\"hooks\"]"
        }' ;;
    esac
fi

# The directories of the old sessions: nothing would forget them any more.
for sessions in "$state"/projects/*/sessions; do
    [ ! -d "$sessions" ] || { rm -rf "$sessions" && echo "removed: $sessions"; }
done
rm "$unfinished"
echo "done. What the files were: $before"
