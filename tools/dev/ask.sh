# Questions for the make commands that ask. Sourced, not run.
#
# Each question takes its answer from a make variable when one is given, so a script or a worker
# runs the command without a terminal. With neither a variable nor a terminal, it stops with the
# usage line instead of waiting for an answer nobody can type.

# Stops with `usage` unless someone can answer at the terminal.
need_terminal() {
	[ -t 0 ] && return
	echo "$1" >&2
	exit 1
}

# Prints the option picked from the numbered list: the `given` answer when there is one, else
# the one typed. Accepts a number or an option's name.
#   choose <given> <prompt> <usage> <option>...
# An option may carry a label after a tab, shown in the list: $'reset\tReset to an empty database'.
choose() {
	local given=$1 prompt=$2 usage=$3
	shift 3
	local options=("$@") answer i name
	if [ -z "$given" ]; then
		need_terminal "$usage"
		echo "$prompt" >&2
		for i in "${!options[@]}"; do
			name=${options[$i]%%$'\t'*}
			case "${options[$i]}" in
			*$'\t'*) printf '  %2d) %-22s %s\n' $((i + 1)) "$name" "${options[$i]#*$'\t'}" >&2 ;;
			*) printf '  %2d) %s\n' $((i + 1)) "$name" >&2 ;;
			esac
		done
		read -r -p "Pick one: " answer || true
	else
		answer=$given
	fi
	if [[ "$answer" =~ ^[0-9]+$ ]] && [ "$answer" -ge 1 ] && [ "$answer" -le ${#options[@]} ]; then
		echo "${options[$((answer - 1))]%%$'\t'*}"
		return
	fi
	for i in "${!options[@]}"; do
		name=${options[$i]%%$'\t'*}
		if [ "$answer" = "$name" ]; then
			echo "$name"
			return
		fi
	done
	echo "Unknown choice: ${answer:-none}. $usage" >&2
	exit 1
}

# Prints each option picked, one per line: from the `given` answer (names or numbers separated by
# spaces, or `none`) when there is one, else from what's typed. Enter picks none.
#   choose_many <given> <prompt> <usage> <option>...
choose_many() {
	local given=$1 prompt=$2 usage=$3
	shift 3
	local options=("$@") answer=() i pick
	if [ -z "$given" ]; then
		need_terminal "$usage"
		echo "$prompt" >&2
		for i in "${!options[@]}"; do printf '  %2d) %s\n' $((i + 1)) "${options[$i]}" >&2; done
		read -r -p "Pick any, separated by spaces (Enter for none): " -a answer || true
	elif [ "$given" != none ]; then
		read -r -a answer <<<"$given"
	fi
	for pick in ${answer[@]+"${answer[@]}"}; do
		choose "$pick" "" "$usage" "${options[@]}"
	done
}

# Succeeds for yes. The `given` answer (1, y, yes, 0, n, no) skips the question. Enter takes the
# default, no unless the fourth argument is y.
#   confirm <given> <question> <usage> [y]
confirm() {
	local given=$1 question=$2 usage=$3 default=${4:-n} answer
	if [ -n "$given" ]; then
		answer=$given
	else
		need_terminal "$usage"
		if [ "$default" = y ]; then
			read -r -p "$question [Y/n] " answer || true
		else
			read -r -p "$question [y/N] " answer || true
		fi
		answer=${answer:-$default}
	fi
	case "$answer" in
	1 | [yY] | [yY][eE][sS]) return 0 ;;
	0 | [nN] | [nN][oO]) return 1 ;;
	*) echo "Unknown answer: $answer. $usage" >&2; exit 1 ;;
	esac
}
