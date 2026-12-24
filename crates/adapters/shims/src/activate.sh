# Puts the shims of a vega 2.0 Session first on PATH again.
#
# Sourced, not run, by the startup file of the shell a harness runs its
# commands in: such a shell may put other directories in front (a login
# shell on macOS does, with path_helper), and then the tools are found
# before their shims. POSIX sh, so bash and zsh can both source it.
#
# It acts only in a Session (VEGA2_TOKEN_FILE or VEGA2_TOKEN is set, and
# VEGA2_SHIMS names the directory of the shims) and only in a shell that
# is not interactive: the shells of an agent's commands never are, and a
# shell a human opens with the environment of a Session stays as it is.
# Everywhere else nothing changes. Adapted from vega 1.0 (shims/activate.sh).
case $- in
*i*) ;;
*)
	case "${VEGA2_TOKEN_FILE:-}${VEGA2_TOKEN:-}" in
	'') ;;
	*)
		case "${VEGA2_SHIMS:-}" in
		/*)
			# First, not just present: it may have been moved back.
			case "$PATH" in
			"$VEGA2_SHIMS":*) ;;
			*) export PATH="$VEGA2_SHIMS:$PATH" ;;
			esac
			;;
		esac
		;;
	esac
	;;
esac
