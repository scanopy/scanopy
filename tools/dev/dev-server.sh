#!/usr/bin/env bash
# `make dev-server`: the server from this checkout, on port 60072, against the local Postgres.
#
# It asks whether test machines will connect to it (`make install-test`, or a daemon on another
# machine). Their install commands then name this Mac's LAN address instead of localhost, which
# inside a test machine is the machine itself. The license check-ins of self-hosted servers
# installed from those commands come here too. The LAN address stays the opt-in: OIDC sign-in's
# callback is registered for localhost, and the address changes with the network.
#
# TEST_MACHINES=1 (or 0) answers the question.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=ask.sh
. "$ROOT/tools/dev/ask.sh"

usage="Usage: make dev-server [TEST_MACHINES=1]"
test_machines=false
if confirm "${TEST_MACHINES:-}" "Will test machines connect to this server?" "$usage"; then
	test_machines=true
fi

cd "$ROOT"
make generate-fixtures
export DATABASE_URL="postgresql://postgres:password@localhost:5432/scanopy"
if $test_machines; then
	SCANOPY_PUBLIC_URL="$(tools/install/install-test-env.sh dev-server-url)"
	export SCANOPY_PUBLIC_URL
	export SCANOPY_LICENSE_SERVER_URL="$SCANOPY_PUBLIC_URL"
	# The dev server runs as Cloud, which refuses to poll a daemon on a private address. Every test
	# machine has one, so a Server Poll daemon on it needs this.
	export SCANOPY_ALLOW_PRIVATE_DAEMON_URLS_FOR_TESTING=true
	echo "Install commands will name $SCANOPY_PUBLIC_URL, which test machines reach."
fi
cd backend
# OP_RUN comes from the Makefile: `op run` when .env holds 1Password references.
exec ${OP_RUN:-} cargo run --bin server -- --log-level debug
