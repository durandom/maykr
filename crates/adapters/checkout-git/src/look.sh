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

say() {
	printf '%s\t%s\n' "$1" "$2"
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
dir=$(cd -- "$path" 2>/dev/null && pwd -P) || {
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
	own=$("$git" rev-parse --absolute-git-dir 2>&1) || {
		say no repository
		say said "$(printf '%s\n' "$own" | head -n 1)"
		exit 0
	}
	common=$("$git" rev-parse --git-common-dir) || exit 3
	common=$(cd -- "$common" && pwd -P) || exit 3
	own=$(cd -- "$own" && pwd -P) || exit 3
fi

at() {
	"$git" --git-dir="$common" "$@"
}

top=
if [ "$(basename -- "$common")" = .bare ]; then
	layout=bare_with_worktrees
	top=$(dirname -- "$common")
elif [ "$own" != "$common" ]; then
	layout=worktree
	if [ "$(at rev-parse --is-bare-repository)" = true ]; then
		# A worktree of a bare repository has no main checkout.
		top=$("$git" rev-parse --show-toplevel) || exit 3
	else
		top=$(dirname -- "$common")
	fi
elif [ "$(at rev-parse --is-bare-repository)" = true ]; then
	layout=bare
else
	layout=plain
	top=$("$git" rev-parse --show-toplevel 2>/dev/null) || top=$(dirname -- "$common")
fi
say layout "$layout"
if [ -n "$top" ]; then
	say top "$top"
	say name "$(basename -- "$top")"
else
	say name "$(basename -- "$common")"
fi

# The remotes; `origin` is the one that is proposed, else the first.
proposed=
address=
for remote in $(at remote); do
	url=$(at remote get-url -- "$remote" 2>/dev/null) || continue
	printf 'remote\t%s\t%s\n' "$remote" "$url"
	if [ "$remote" = origin ] || [ -z "$proposed" ]; then
		proposed=$remote
		address=$url
	fi
done

# The main line: what the checkout knows, else what the remote says.
base=
if [ -n "$proposed" ]; then
	head=$(at symbolic-ref --quiet --short "refs/remotes/$proposed/HEAD" 2>/dev/null)
	base=${head#"$proposed/"}
	if [ -n "$base" ]; then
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
				kill "$asked" 2>/dev/null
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
	# An old shell reads a `)` of a `case` as the end of `$(`: none here.
	files=$(at worktree list --porcelain | while read -r word rest; do
		if [ "$word" = worktree ]; then
			tree=$rest
		elif [ "$word" = branch ] && [ "$rest" = "refs/heads/${base:-main}" ]; then
			printf '%s\n' "$tree"
		fi
	done | head -n 1)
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
[ -n "$prefix" ] && say prefix "$prefix"

# How many beads its last export holds, when it has one.
if [ -f "$store/issues.jsonl" ]; then
	all=$(grep -c '"id"[[:space:]]*:' "$store/issues.jsonl")
	other=$(grep '"_type"[[:space:]]*:' "$store/issues.jsonl" | grep -vc '"_type"[[:space:]]*:[[:space:]]*"issue"')
	say beads "$((all - other))"
fi
exit 0
