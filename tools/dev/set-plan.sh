#!/usr/bin/env bash
# `make set-plan`: puts every organization in the local database on one plan. TO=pro answers
# which. The values mirror backend/src/server/billing/plans.rs. A self-hosted server with a valid
# license key sets its organizations' plan from the key's tier when it starts, replacing these.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
# shellcheck source=ask.sh
. "$ROOT/tools/dev/ask.sh"

# type, base_cents, rate, trial_days, seat_cents, site_cents, included_seats, included_sites,
# included_orgs. Every plan has host_cents and included_hosts null.
plan_values() {
	case "$1" in
	community) echo 'Community 0 Month 0 null null 1 1 1' ;;
	free) echo 'Free 0 Month 0 null null 1 1 null' ;;
	starter) echo 'Starter 0 Month 0 null null null null null' ;;
	pro) echo 'Pro 9999 Month 14 null 2500 1 3 null' ;;
	business) echo 'Business 24999 Month 14 1500 1500 5 15 null' ;;
	enterprise) echo 'Enterprise 0 Month 0 null null null null null' ;;
	demo) echo 'Demo 0 Month 0 null null null null null' ;;
	self-hosted-standard) echo 'SelfHostedStandard 400000 Year 14 null null 25 50 1' ;;
	self-hosted-plus) echo 'SelfHostedPlus 700000 Year 14 null null 50 100 1' ;;
	esac
}

plan=$(choose "${TO:-}" "Put every organization on which plan?" \
	"Usage: make set-plan TO=<community|free|starter|pro|business|enterprise|demo|self-hosted-standard|self-hosted-plus>" \
	community free starter pro business enterprise demo self-hosted-standard self-hosted-plus)

read -r type base rate trial seat site seats sites orgs <<<"$(plan_values "$plan")"
json="{\"type\": \"$type\", \"base_cents\": $base, \"rate\": \"$rate\", \"trial_days\": $trial, \"seat_cents\": $seat, \"site_cents\": $site, \"host_cents\": null, \"included_seats\": $seats, \"included_sites\": $sites, \"included_hosts\": null, \"included_orgs\": $orgs}"

echo "Setting every organization to $type..."
docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
	"UPDATE organizations SET plan = '$json'::jsonb, plan_status = 'active'"
echo "Done."
