#!/usr/bin/env bash
# `make db`: the local Postgres the dev server uses, in the scanopy-postgres container on 5432.
# DO=<action> answers what to do.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=ask.sh
. "$ROOT/tools/dev/ask.sh"

URL=postgresql://postgres:password@localhost:5432/scanopy

action=$(choose "${DO:-}" "What should happen to the dev database?" \
	"Usage: make db DO=<setup|reset|migrate|dump|remove>" \
	$'setup\tStart Postgres in a container, if it isn\'t running' \
	$'reset\tRemove the container and its data, and start an empty one' \
	$'migrate\tApply the migrations' \
	$'dump\tDump the database to ~/dev/scanopy/scanopy.sql' \
	$'remove\tStop and remove the container. The data stays in the scanopy-pgdata volume')

setup() {
	echo "Starting PostgreSQL..."
	docker run -d --name scanopy-postgres \
		-e POSTGRES_USER=postgres -e POSTGRES_PASSWORD=password -e POSTGRES_DB=scanopy \
		-v scanopy-pgdata:/var/lib/postgresql/data -p 5432:5432 postgres:17-alpine >/dev/null || echo "Already running"
	sleep 3
	echo "PostgreSQL ready at localhost:5432"
}

remove() {
	docker stop scanopy-postgres >/dev/null 2>&1 || true
	docker rm scanopy-postgres >/dev/null 2>&1 || true
	echo "Removed scanopy-postgres."
}

case "$action" in
setup) setup ;;
reset) remove && docker volume rm scanopy-pgdata >/dev/null 2>&1; setup ;;
migrate) cd "$ROOT/backend" && ${SCANOPY_BUILD_WRAPPER:-} cargo run --bin migrate -- --database-url "$URL" ;;
dump)
	docker exec -t scanopy-postgres pg_dump -U postgres -d scanopy >"$HOME/dev/scanopy/scanopy.sql"
	echo "Dumped to ~/dev/scanopy/scanopy.sql"
	;;
remove) remove ;;
esac
