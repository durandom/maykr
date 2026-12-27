# Runs the HUD in this terminal again and again: whenever it ends, the
# program that is installed now starts in its place.
#
#   $1  the program, by its absolute path
#   $2  where the daemon listens
program=$1
daemon=$2

# The server of the mux may have been started inside a session. Nothing of a
# session reaches the HUD: with a token it would not start, and it is no seat.
# In the C locale: another one stops at bytes that are no text.
for name in $(env | LC_ALL=C sed -n 's/^\(MAYKR_[A-Za-z0-9_]*\)=.*/\1/p'); do
    unset "$name"
done
export MAYKR_DAEMON="$daemon" MAYKR_HUD_PROGRAM="$program"

# Ctrl-C ends a wait, and not this loop.
trap : INT QUIT

pause=0
while :; do
    began=$(date +%s)
    "$program"
    code=$?
    lived=$(($(date +%s) - began))
    if [ "$code" -eq 0 ]; then
        pause=0
        sleep 1
        continue
    fi
    # One that was killed leaves the terminal as it had it: raw, on its
    # second screen, telling of the mouse. What it said stays on the first.
    stty sane 2>/dev/null
    printf '\033[?1049l\033[?1000l\033[?1002l\033[?1003l\033[?1006l\033[?2004l\033[?25h'
    # Twice as long after every failure, up to half a minute, until one has
    # lived for a while.
    if [ "$pause" -eq 0 ] || [ "$lived" -ge 10 ]; then
        pause=2
    else
        pause=$((pause * 2))
        [ "$pause" -le 30 ] || pause=30
    fi
    echo "maykr: $program ended with $code. It starts again in $pause s; Ctrl-C starts it now." || {
        # The terminal is gone, and the hang-up did not end this shell: it is
        # ignored where the server of the mux was started so.
        exit 1
    }
    sleep "$pause"
done
