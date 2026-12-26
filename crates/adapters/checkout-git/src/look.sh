# The look at a path, for a repository that shall become a Project.
#
# $1 the path, $2 the git to ask, $3 how many seconds a remote may take to
# say what its main line is, and after them the files that say how a
# checkout is checked.
#
# It writes nothing, and it runs no program of the repository: it asks git
# for names, reads a few files of an old store, and asks the remote for its
# main line from outside the repository, where no setting of the repository
# counts. Every line of its answer is a word, a tab and what was found.

# No name is a pattern here.
set -f

named=$1
git=$2
patience=$3
shift 3

# A name or an address may hold a line break, and what stands behind it would
# be read as a fact of its own. So nothing is said of such a repository.
say() {
	case $2 in
	*[[:cntrl:]]*)
		printf 'no\tlines\n'
		exit 0
		;;
	esac
	printf '%s\t%s\n' "$1" "$2"
}

# The directory it is in, by the name it has on the disk: where a file
# system knows a name in any case, the shell keeps the one that was typed.
here() {
	env pwd -P
}

case $named in
'~') path=$HOME ;;
'~/'*) path=$HOME/${named#'~/'} ;;
/*) path=$named ;;
*)
	say no absolute
	exit 0
	;;
esac
say path "$path"

if [ ! -e "$path" ] && [ ! -L "$path" ]; then
	say no missing
	exit 0
fi
dir=$(cd -- "$path" 2>/dev/null && here) || {
	say no directory
	exit 0
}
command -v "$git" >/dev/null 2>&1 || {
	say no git
	exit 0
}

# Nothing of git asks a person, and nothing of it pages.
export GIT_TERMINAL_PROMPT=0 GIT_PAGER=cat GIT_OPTIONAL_LOCKS=0

# A bare repository in `.bare`, with or without the file that leads there.
if [ -d "$dir/.bare" ] && "$git" --git-dir="$dir/.bare" rev-parse --git-dir >/dev/null 2>&1; then
	common=$dir/.bare
	own=$common
else
	cd -- "$dir" || exit 3
	own=$("$git" rev-parse --absolute-git-dir 2>/dev/null) || {
		say no repository
		say said "$("$git" rev-parse --absolute-git-dir 2>&1 | head -n 1 | tr '[:cntrl:]' ' ')"
		exit 0
	}
	common=$("$git" rev-parse --git-common-dir) || exit 3
	common=$(cd -- "$common" && here) || exit 3
	own=$(cd -- "$own" && here) || exit 3
fi

at() {
	"$git" --git-dir="$common" "$@"
}

# The worktrees that are there, each with its branch behind it.
trees() {
	tree=
	at worktree list --porcelain | while read -r word rest; do
		# A bare repository is in the list too, and has no commit there.
		case $word in
		(worktree) tree=$rest ;;
		(branch) [ -d "$tree" ] && printf '%s\t%s\n' "$rest" "$tree" ;;
		(detached) [ -d "$tree" ] && printf '\t%s\n' "$tree" ;;
		esac
	done
}

bare=$(at rev-parse --is-bare-repository)
top=
if [ "$(basename -- "$common")" = .bare ]; then
	if [ -n "$(trees)" ]; then
		layout=bare_with_worktrees
		top=$(dirname -- "$common")
	else
		layout=bare
	fi
elif [ "$own" = "$common" ] && [ "$bare" = true ]; then
	layout=bare
elif [ "$own" != "$common" ] && { [ "$bare" = true ] || [ "$(basename -- "$common")" != .git ]; }; then
	# There is no main checkout: the repository lies somewhere by itself.
	layout=lone_worktree
	top=$("$git" rev-parse --show-toplevel) || exit 3
elif [ "$own" != "$common" ]; then
	layout=worktree
	top=$(dirname -- "$common")
else
	layout=plain
	top=$("$git" rev-parse --show-toplevel 2>/dev/null) || top=$(dirname -- "$common")
fi
# A repository can say that its files are in any directory. Only one from
# which git finds this repository is a checkout of it.
case $layout in
plain | worktree)
	back=$(cd -- "$top" 2>/dev/null && "$git" rev-parse --absolute-git-dir 2>/dev/null)
	if [ -z "$back" ] || ! [ "$back" -ef "$common" ]; then
		say no elsewhere
		exit 0
	fi
	;;
esac
say layout "$layout"
if [ -n "$top" ]; then
	say top "$top"
	say name "$(basename -- "$top")"
elif [ "$(basename -- "$common")" = .bare ]; then
	say name "$(basename -- "$(dirname -- "$common")")"
else
	say name "$(basename -- "$common")"
fi

# The remotes; `origin` is the one that is proposed, else the first.
proposed=
address=
for remote in $(at remote); do
	url=$(at remote get-url -- "$remote" 2>/dev/null) || continue
	say "$(printf 'remote\t%s' "$remote")" "$url"
	if [ "$remote" = origin ] || [ -z "$proposed" ]; then
		proposed=$remote
		address=$url
	fi
done

# What a process started, and what those started: a number a line.
below() {
	for started in $(ps -ax -o pid= -o ppid= | awk -v by="$1" '$2 == by { print $1 }'); do
		echo "$started"
		below "$started"
	done
}

# The main line: what the checkout knows, else what the remote says.
base=
if [ -n "$proposed" ]; then
	# By its whole name: the short one is longer where a branch here is
	# called alike. And only where it is still there: a remote that renamed
	# its main line leaves the old name behind.
	line=refs/remotes/$proposed
	head=$(at symbolic-ref --quiet "$line/HEAD" 2>/dev/null)
	if [ "${head#"$line/"}" != "$head" ] && at rev-parse --verify --quiet "$head" >/dev/null 2>&1; then
		base=${head#"$line/"}
		say head "$base"
	else
		# From the root, where no setting of the repository counts, over
		# the ways a forge is reached and no other, and without a question.
		base=$(
			cd / || exit 0
			export GIT_ALLOW_PROTOCOL=file:git:http:https:ssh
			export GIT_SSH_COMMAND="ssh -oBatchMode=yes -oConnectTimeout=$patience"
			"$git" ls-remote --symref -- "$address" HEAD 2>/dev/null &
			asked=$!
			(
				trap 'kill "$nap" 2>/dev/null; exit 0' TERM
				sleep "$patience" &
				nap=$!
				wait "$nap"
				# With all it started: the helper of a git that asks over
				# the web waits for the remote, not for the git before it.
				# shellcheck disable=SC2046
				kill $(below "$asked") "$asked" 2>/dev/null
			) >/dev/null 2>&1 &
			guard=$!
			wait "$asked"
			kill "$guard" 2>/dev/null
		)
		base=$(printf '%s\n' "$base" | sed -n 's|^ref: refs/heads/\(.*\)[[:space:]]HEAD$|\1|p' | head -n 1)
		[ -n "$base" ] && say says "$base"
	fi
fi

# Where the files of the main line are.
files=$top
if [ "$layout" = bare_with_worktrees ]; then
	files=$(trees | sed -n "s|^refs/heads/$(printf '%s\n' "${base:-main}" | sed 's/[].*^$|\\[]/\\&/g')	||p" | head -n 1)
fi
if [ -n "$files" ]; then
	for sign in "$@"; do
		[ -f "$files/$sign" ] && say sign "$sign"
	done
fi

# An old store: beside the files, or in the bare repository.
old=
for place in "$top" "$common" "$files"; do
	if [ -n "$place" ] && [ -d "$place/.beads" ]; then
		old=$place
		break
	fi
done
[ -n "$old" ] || exit 0
say old "$old"
store=$old/.beads

# Its prefix: what its settings say, else what an id begins with.
prefix=
if [ -f "$store/config.yaml" ]; then
	prefix=$(sed -n 's/^issue-prefix:[[:space:]]*"\{0,1\}\([^"#[:space:]]*\).*$/\1/p' "$store/config.yaml" | head -n 1)
fi
id=
if [ -z "$prefix" ] && [ -f "$store/issues.jsonl" ]; then
	id=$(sed -n 's/^.*"id"[[:space:]]*:[[:space:]]*"\([^"]*\)".*$/\1/p' "$store/issues.jsonl" | head -n 1)
fi
if [ -z "$prefix" ] && [ -z "$id" ] && [ -f "$store/last-touched" ]; then
	id=$(head -n 1 "$store/last-touched")
fi
case $id in
*-*) prefix=${id%-*} ;;
esac
# Else what it calls its database: the prefix, with `_` for a dash and for a
# dot. Which one it was the name does not say, and `beads` is what one is
# called that was given no name.
if [ -z "$prefix" ] && [ -f "$store/metadata.json" ]; then
	name=$(sed -n 's/^.*"dolt_database"[[:space:]]*:[[:space:]]*"\([^"]*\)".*$/\1/p' "$store/metadata.json" | head -n 1)
	case $name in
	beads | *_*) ;;
	*) prefix=$name ;;
	esac
fi
[ -n "$prefix" ] && say prefix "$prefix"

# How many beads its last export holds, when it has one.
if [ -f "$store/issues.jsonl" ]; then
	all=$(grep -c '"id"[[:space:]]*:' "$store/issues.jsonl")
	other=$(grep '"_type"[[:space:]]*:' "$store/issues.jsonl" | grep -vc '"_type"[[:space:]]*:[[:space:]]*"issue"')
	say beads "$((all - other))"
fi
exit 0
