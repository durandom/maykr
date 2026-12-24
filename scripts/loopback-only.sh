#!/bin/sh
# Runs a command that can reach no other host, where the system can hold it
# to that, and says when it cannot. The first word is who says so.
#
#   sh scripts/loopback-only.sh <name> <command> [arguments]
set -eu
name=$1
shift
if [ -x /usr/bin/sandbox-exec ]; then
    echo "$name: the system refuses every connection to another host"
    exec /usr/bin/sandbox-exec -p '(version 1)
        (allow default)
        (deny network-outbound (remote ip "*:*"))
        (allow network-outbound (remote ip "localhost:*"))' "$@"
fi
echo "$name: no sandbox-exec here: only the stage itself keeps the sessions on this host"
exec "$@"
