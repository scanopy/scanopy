.PHONY: daemon-build daemon-rebuild daemon-dev daemon-fix-perms daemon-stall daemon-stall-clear help build test test-unit clean format seed-target lint lint-migrations generate-schema generate-messages generate-fixtures refresh-vendored-data third-party-notices seed-dev set-plan-community set-plan-starter set-plan-pro set-plan-team set-plan-business set-plan-enterprise set-plan-self-hosted-standard set-plan-self-hosted-plus test-plan test-merge test-results install-dev-mac install-dev-linux install-dev-windows snmp-seed-credentials snmp-fixtures snmp-deploy snmp-verify snmp-status ssh-lab-deploy ssh-lab-verify ssh-lab-status ssh-lab-rotate-hostkey wol-lab-provision wol-lab-listener wol-lab-sleep wol-lab-hibernate wol-lab-verify wol-lab-status wol-lab-log libvirt-lab-provision libvirt-lab-status libvirt-lab-capture dcp-start dcp-stop dcp-verify dcp-status docker-proxy-up docker-proxy-up-tls docker-proxy-down docker-proxy-status podman-proxy-up podman-proxy-up-tls podman-proxy-down podman-proxy-status podman-workload-up podman-workload-down podman-lab-up podman-lab-down unifi-status unifi-capture issue-license new-terms-update daemon-clean daemon-purge daemon-logs daemon-restart daemon-stop daemon-start daemon-config dev-server-selfhosted selfhosted selfhosted-host-compose selfhosted-host-binary selfhosted-host-shell selfhosted-host-windows-shell selfhosted-host-copy selfhosted-host-offline selfhosted-host-load selfhosted-host-down

DAYS ?= 365
PLAN ?= standard

# Prefix for recipe lines that compile or run tests. Empty by default, so make behaves as
# usual for people and CI. Agent sessions set it to the shared build lock, so concurrent
# worktrees queue instead of exhausting the machine. Long-running dev servers are not wrapped.
SCANOPY_BUILD_WRAPPER ?=

# A value in .env can be a 1Password reference rather than the secret itself, e.g.
#   SCANOPY_LICENSE_SIGNING_KEY=op://Scanopy/License Key Pair/scanopy_license_private.pem
# The reference may be quoted ("op://..." or 'op://...').
# When .env holds at least one and the `op` CLI is installed, the dev server runs under
# `op run`, which resolves the references into its environment at launch. The server's own
# dotenv load then leaves those values alone, so the resolved secret wins over the reference.
# With no references in .env, no .env, or no op CLI, the command runs unchanged.
OP_RUN := $(shell [ -f .env ] && grep -qE '^[A-Za-z_][A-Za-z0-9_]*=["'\'']?op://' .env && command -v op >/dev/null 2>&1 && echo 'op run --env-file=$(CURDIR)/.env --')

# `sudo cargo` leaves root-owned files through backend/target, and every later build then dies with
# "Permission denied" on a fingerprint file. Targets that need root elevate only for that step.
ifneq ($(SUDO_USER),)
$(error Run make without sudo. Targets elevate only where they must. A build as root makes backend/target root-owned)
endif

help:
	@echo "Scanopy Development Commands"
	@echo ""
	@echo "  make fresh-db       - Clean and set up a new database"
	@echo "  make setup-db       - Set up database"
	@echo "  make clean-db       - Clean up database"
	@echo "  make migrate-db     - Run any database migrations"
	@echo "  make seed-dev       - Create dev user after migrate-db (dev@localhost / password123)"
	@echo "  make clean-daemon   - Remove daemon config file"
	@echo "  make dump-db        - Dump database to /scanopy"
	@echo "  make dev-server     - Start server dev environment"
	@echo "  make dev-ui         - Start ui"
	@echo "  make dev-daemon     - Start daemon dev environment"
	@echo "  make dev-container  - Start containerized development environment using docker-compose.test.yml (server + ui + daemon)"
	@echo "  make dev-container-rebuild  - Rebuild and start containerized dev environment"
	@echo "  make dev-container-rebuild-clean  - Rebuild, clean, and start containerized dev environment"
	@echo "  make dev-down       - Stop development containers"
	@echo "  make build          - Build production Docker images (server + daemon)"
	@echo "  make test           - Run all tests (includes integration tests)"
	@echo "  make test-unit      - Run unit tests only (no Docker/database required)"
	@echo "  make lint           - Run all linters (includes lint-migrations)"
	@echo "  make lint-migrations - Lint post-20260501 migrations with squawk"
	@echo "  make format         - Format all code"
	@echo "  make seed-target    - Start a new worktree's backend/target from the main checkout's third-party crates"
	@echo "  make generate-types  - Generate TypeScript types from Rust"
	@echo "  make generate-messages - Generate i18n message functions from messages/*.json"
	@echo "  make generate-fixtures - Regenerate ui/src/lib/data/*.json, email icon tiles and logos from backend; skipped when backend/ is unchanged"
	@echo "  make generate-fixtures FORCE=1 - Regenerate everything and re-download every logo"
	@echo "  make generate-schema - Generate database schema diagram (requires tbls)"
	@echo "  make issue-license  - Issue a signed Scanopy license key (requires LICENSE_SECRET_CMD + LICENSE_SECRET_REF env vars; PLAN defaults to standard, DAYS to 365)"
	@echo "  make new-terms-update - Create a terms update file (cloud emails users notice of it); prompts for the effective date and documents"
	@echo "  make clean          - Clean build artifacts and containers"
	@echo "  make install-dev-mac      - Install development dependencies on macOS"
	@echo "  make install-dev-linux    - Install development dependencies on Linux"
	@echo "  make install-dev-windows  - Install development dependencies on Windows"
	@echo ""
	@echo "Daemon (local install management, macOS):"
	@echo "  make daemon-dev      - Foreground dev loop: stop the service, run your build with logs"
	@echo "                         on stdout, restore the service on Ctrl-C"
	@echo "  make daemon-rebuild  - Rebuild, install into the background service, restart, tail log"
	@echo "  make daemon-build    - Build the daemon binary only (never run this under sudo)"
	@echo "  make daemon-fix-perms - Reclaim backend/target after an accidental 'sudo cargo' run"
	@echo "  make daemon-clean    - Uninstall the locally-installed daemon (service + config); [PURGE=--purge]"
	@echo "  make daemon-purge    - Uninstall with --purge (also removes the binary)"
	@echo "  make daemon-logs     - Tail the last 40 lines of the daemon log"
	@echo "  make daemon-restart  - Restart the daemon via launchctl"
	@echo "  make daemon-stop     - Stop the background daemon service"
	@echo "  make daemon-start    - Start the background daemon service"
	@echo "  make daemon-config   - Open the daemon config.json in VS Code"
	@echo ""
	@echo "Plan Management (sets plan for all organizations):"
	@echo "  make set-plan-community   - Set to Community (free)"
	@echo "  make set-plan-starter     - Set to Starter"
	@echo "  make set-plan-pro         - Set to Pro"
	@echo "  make set-plan-team        - Set to Team"
	@echo "  make set-plan-business    - Set to Business"
	@echo "  make set-plan-enterprise  - Set to Enterprise"
	@echo "  make set-plan-self-hosted-standard - Set to Self-Hosted Standard"
	@echo "  make set-plan-self-hosted-plus     - Set to Self-Hosted Plus"
	@echo ""
	@echo "Test Environments:"
	@echo "  make snmp-seed-credentials - Seed the SNMP sim credentials into the DB, assigned to every network"
	@echo "  make snmp-fixtures   - Generate the sim devices from their typed definitions"
	@echo "  make snmp-deploy     - Generate, push to the test VM, rebuild every agent, then verify"
	@echo "  make snmp-verify     - Query the SNMP test hosts and check sysName (see tools/snmp/SNMP-TEST-ENV.md)"
	@echo "  make snmp-status     - Ping the SNMP test hosts to check reachability"
	@echo "  make ssh-lab-deploy  - Push the SSH credential lab to the test VM, rebuild every target, then verify"
	@echo "  make ssh-lab-verify  - Run each SSH case script against its target (see tools/ssh/SSH-TEST-ENV.md)"
	@echo "  make ssh-lab-status  - Check SSH lab links, addresses, units and the port-22 redirect"
	@echo "  make ssh-lab-rotate-hostkey IP=<ip> - Replace one SSH target's host key"
	@echo "  make wol-lab-provision - Clone the WoL target VM and install the listener (see tools/wol/WOL-TEST-ENV.md)"
	@echo "  make wol-lab-listener  - Reinstall the WoL listener on the Proxmox node"
	@echo "  make wol-lab-sleep     - Shut the WoL target VM down"
	@echo "  make wol-lab-hibernate - Hibernate the WoL target VM to disk"
	@echo "  make wol-lab-verify ADDR=<addr> - Send a magic packet from this Mac and wait for the VM"
	@echo "  make wol-lab-status    - WoL target VM state and listener health"
	@echo "  make libvirt-lab-provision - Build the libvirt KVM host and its guests (see tools/libvirt/LIBVIRT-TEST-ENV.md)"
	@echo "  make libvirt-lab-status    - Every lab domain's state, NICs and addresses"
	@echo "  make libvirt-lab-capture   - Record the inventory output as parse fixtures"
	@echo "  make wol-lab-log       - Last 50 WoL listener log lines"
	@echo "  make dcp-start       - Launch the local PROFINET DCP sim (see tools/dcp/DCP-TEST-ENV.md)"
	@echo "  make dcp-stop        - Stop the local DCP sim"
	@echo "  make dcp-verify      - Send one real DCP Identify request and confirm it answers"
	@echo "  make dcp-status      - Check whether the local DCP sim is running"
	@echo "  make docker-proxy-up - Start Docker proxy test environment (HTTP)"
	@echo "  make docker-proxy-up-tls - Start Docker proxy with TLS"
	@echo "  make docker-proxy-down   - Stop Docker proxy test environment"
	@echo "  make docker-proxy-status - Show Docker proxy status"
	@echo "  make podman-proxy-up - Start Podman proxy test environment (HTTP)"
	@echo "  make podman-proxy-up-tls - Start Podman proxy with TLS"
	@echo "  make podman-proxy-down   - Stop Podman proxy test environment"
	@echo "  make podman-proxy-status - Show Podman proxy status"
	@echo "  make podman-workload-up  - Seed a discoverable Podman pod + containers"
	@echo "  make podman-workload-down - Remove the Podman test workload"
	@echo "  make podman-lab-up       - Rootful Podman (PODMAN_VERSION, default v5.8.9) in Docker, GH #901 layout, read-only proxy on 127.0.0.1:2378 (recreates both)"
	@echo "  make podman-lab-down     - Stop the lab and its proxy"
	@echo "  make unifi-status    - Check both UniFi auth transports (see tools/unifi/UNIFI-TEST-ENV.md)"
	@echo "  make unifi-capture   - Capture devices, networks and port profiles from the UniFi controller"

fresh-db:
	make clean-db
	make setup-db

setup-db:
	@echo "Setting up PostgreSQL..."
	@docker run -d \
		--name scanopy-postgres \
		-e POSTGRES_USER=postgres \
		-e POSTGRES_PASSWORD=password \
		-e POSTGRES_DB=scanopy \
		-p 5432:5432 \
		postgres:17-alpine || echo "Already running"
	@sleep 3
	@echo "PostgreSQL ready at localhost:5432"

clean-db:
	docker stop scanopy-postgres || true
	docker rm scanopy-postgres || true

migrate-db:
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo run --bin migrate -- --database-url postgresql://postgres:password@localhost:5432/scanopy

lint-migrations:
	@cd backend && ./scripts/lint-migrations.sh

seed-dev:
	@echo "Seeding dev database with test user..."
	@docker exec -i scanopy-postgres psql -U postgres -d scanopy < backend/scripts/seed-dev.sql && \
		echo "" && \
		echo "Dev user created! Login with:" && \
		echo "  Email: dev@localhost.com" && \
		echo "  Password: password123"

clean-daemon:
	rm -rf ~/Library/Application\ Support/com.scanopy.daemon

# Where `scanopy-daemon install` puts things on macOS (see daemon/install/macos.rs).
DAEMON_LABEL      := com.scanopy.daemon
DAEMON_PLIST      := /Library/LaunchDaemons/$(DAEMON_LABEL).plist
DAEMON_BIN        := /usr/local/bin/scanopy-daemon
DAEMON_CONFIG_DIR := /Library/Application Support/Scanopy/daemon/scanopy-daemon
DAEMON_BUILT      := backend/target/debug/daemon

daemon-clean:
	cd ./backend && sudo $(DAEMON_BIN) uninstall $(PURGE)

daemon-purge:
	$(MAKE) daemon-clean PURGE=--purge

daemon-logs:
	sudo tail -n 40 /var/log/scanopy/scanopy-daemon.log

daemon-restart:
	sudo launchctl kickstart -k system/$(DAEMON_LABEL)

# bootout unloads the service, so launchd will not restart it until daemon-start loads it again.
daemon-stop:
	sudo launchctl bootout system/$(DAEMON_LABEL)

daemon-start:
	sudo launchctl bootstrap system $(DAEMON_PLIST)

daemon-config:
	open -a "Visual Studio Code" "$(DAEMON_CONFIG_DIR)/config.json"

# Make a debug daemon's next scan spin forever when it reaches PHASE, to test the watchdog's
# restart: `make daemon-stall PHASE=icmp_sweep`. Rejects a PHASE outside STALL_PHASES. When the
# scan starts, its daemon log shows "Debug stall armed" with the phase. The daemon deletes the file
# when it stalls, so the restarted daemon's next scan runs normally. Release builds ignore it.
STALL_PHASES := self_report localhost_integrations network mdns icmp_sweep arp_sweep deep_scan
daemon-stall:
	@case " $(STALL_PHASES) " in *" $(PHASE) "*) test -n "$(PHASE)" ;; *) false ;; esac || { \
		echo "Usage: make daemon-stall PHASE=<phase>, where <phase> is one of: $(STALL_PHASES)"; \
		exit 1; }
	@echo "$(PHASE)" | sudo tee "$(DAEMON_CONFIG_DIR)/debug-stall-phase" > /dev/null
	@echo "Stall armed at $(PHASE). When the next scan starts, its daemon log shows \"Debug stall armed\"."

# Remove a stall daemon-stall set that no scan has reached yet.
daemon-stall-clear:
	sudo rm -f "$(DAEMON_CONFIG_DIR)/debug-stall-phase"

# Build the daemon as *you*, never as root. `sudo cargo build` / `sudo cargo run`
# leaves root-owned files scattered through backend/target, and every later
# non-sudo build then dies with "Permission denied" on a fingerprint file. All the
# targets below build here and only elevate to move or run the finished binary.
daemon-build:
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo build --bin daemon

# Rebuild and push the result into the installed background service.
# Use this when you want the running service to pick up your changes.
daemon-rebuild: daemon-build
	sudo cp $(DAEMON_BUILT) $(DAEMON_BIN)
	sudo launchctl kickstart -k system/$(DAEMON_LABEL)
	@echo "Service restarted on the new binary. Following the log — Ctrl-C to stop watching:"
	@sleep 1
	sudo tail -f /var/log/scanopy/scanopy-daemon.log

# Foreground dev loop: the old ergonomics back.
#
# Stops the background service, runs your freshly built binary in the foreground
# with logs on stdout, and re-bootstraps the service when you Ctrl-C. `--config-dir`
# points at the installed daemon's own config, so the foreground process keeps the
# same identity and API key as the service it replaced — no re-enrolment, and the
# server sees one daemon rather than two fighting over the same registration.
#
# Root because discovery needs raw sockets for ARP. The binary is invoked directly
# rather than through `cargo run`, so cargo never writes anything as root.
daemon-dev: daemon-build
	@echo "Stopping the background service so it doesn't race the foreground one..."
	@sudo launchctl bootout system/$(DAEMON_LABEL) 2>/dev/null || true
	@trap 'echo; echo "Restoring the background service..."; sudo launchctl bootstrap system $(DAEMON_PLIST) 2>/dev/null || true' EXIT INT TERM; \
	sudo $(DAEMON_BUILT) --config-dir "$(DAEMON_CONFIG_DIR)" --log-level debug

# Recover from a past `sudo cargo` run: hand backend/target back to you.
daemon-fix-perms:
	@echo "Reclaiming root-owned build artifacts under backend/target..."
	sudo chown -R "$$(id -u):$$(id -g)" backend/target
	@echo "Done. 'make daemon-build' should work now."

dump-db:
	docker exec -t scanopy-postgres pg_dump -U postgres -d scanopy > ~/dev/scanopy/scanopy.sql  

dev-fresh:
	make fresh-db
	make migrate-db
	make generate-fixtures
	@trap 'kill 0' EXIT; \
	cd ui && npm run dev & \
	export DATABASE_URL="postgresql://postgres:password@localhost:5432/scanopy" && \
	cd backend && $(OP_RUN) cargo run --bin server -- --log-level debug

test-merge:
	@if ! git diff --quiet || ! git diff --cached --quiet; then \
		echo "Working tree is dirty. Commit or stash changes first."; \
		echo "  git stash  OR  git add -A && git commit -m 'WIP'"; \
		exit 1; \
	fi
	@current=$$(git branch --show-current); \
	if [ "$$current" = "test" ]; then \
		echo "Already on test branch. Reset first with: git checkout dev && git branch -D test"; \
		exit 1; \
	fi; \
	branches=$$(git worktree list --porcelain | grep '^branch' | sed 's|branch refs/heads/||' | grep -v "$$current" | grep -v '^test$$'); \
	if [ -z "$$branches" ]; then \
		echo "No worktree branches found to merge."; \
		exit 1; \
	fi; \
	echo "Creating test branch from $$current..."; \
	echo "Branches to merge:"; \
	for b in $$branches; do echo "  - $$b"; done; \
	echo ""; \
	git checkout -b test; \
	for branch in $$branches; do \
		echo "Merging $$branch..."; \
		if git merge "$$branch" --no-edit; then \
			echo "  ✓ $$branch merged"; \
		else \
			echo ""; \
			echo "  ✗ $$branch has conflicts. Resolve, then:"; \
			echo "    git add -A && git merge --continue"; \
			remaining=""; \
			skip=true; \
			for b in $$branches; do \
				if [ "$$skip" = false ]; then remaining="$$remaining $$b"; fi; \
				if [ "$$b" = "$$branch" ]; then skip=false; fi; \
			done; \
			if [ -n "$$remaining" ]; then \
				echo "  Then merge remaining branches:"; \
				for b in $$remaining; do echo "    git merge $$b --no-edit"; done; \
			fi; \
			echo "  Then: make generate-types && make test-plan"; \
			exit 1; \
		fi; \
	done; \
	echo ""; \
	echo "All branches merged. Run 'make generate-types && make test-plan' next."

test-plan:
	@echo "Collecting TEST_PLAN.json from this repo and worktrees..."
	@# The main checkout is included first: work done directly on a branch here needs
	@# testing just as much as work done in a worktree, and the worktree glob below
	@# cannot match it — "scanopy" has no hyphen, so it fails "*/scanopy-*/".
	@# Tests already passed in the TEST_RESULTS.json beside a plan are left out.
	@node tools/testing/collect-test-plans.cjs \
		$$(ls TEST_PLAN.json 2>/dev/null) \
		$$(find .. -maxdepth 2 -name "TEST_PLAN.json" -path "*/scanopy-*/TEST_PLAN.json" 2>/dev/null)
	@echo "Opening test runner..."
	@open tools/testing/test-runner.html 2>/dev/null || xdg-open tools/testing/test-runner.html 2>/dev/null || echo "Open tools/testing/test-runner.html in your browser"

test-results:
	@if [ ! -f TEST_RESULTS.json ]; then \
		echo "TEST_RESULTS.json not found. Export from test runner first."; \
		exit 1; \
	fi
	@echo "Distributing results to worktrees..."
	@# Read from a snapshot, not from TEST_RESULTS.json directly. `git worktree list`
	@# includes the main checkout, so when work is done on a branch here the loop
	@# writes that branch's slice straight back over the file it is reading — and
	@# every worktree visited afterwards finds only that slice and is skipped.
	@src=$$(mktemp); cp TEST_RESULTS.json "$$src"; \
	for wt in $$(git worktree list --porcelain | grep '^worktree ' | sed 's/^worktree //'); do \
		branch=$$(git -C "$$wt" branch --show-current 2>/dev/null); \
		if [ -z "$$branch" ]; then continue; fi; \
		if grep -q "\"$$branch\"" "$$src" 2>/dev/null; then \
			node -e " \
				const r = JSON.parse(require('fs').readFileSync('$$src', 'utf8')); \
				const d = r['$$branch']; \
				if (d) { require('fs').writeFileSync('$$wt/TEST_RESULTS.json', JSON.stringify({'$$branch': d}, null, 2)); } \
			" && echo "  $$branch -> $$wt/TEST_RESULTS.json"; \
		fi; \
	done; \
	rm -f "$$src"
	@echo "Done. Agents can read TEST_RESULTS.json in their worktree."

dev-server:
	make generate-fixtures
	@export DATABASE_URL="postgresql://postgres:password@localhost:5432/scanopy" && \
	cd backend && $(OP_RUN) cargo run --bin server -- --log-level debug

# Unenrolled foreground daemon against a local server. For a daemon that is already
# installed as a service, prefer `make daemon-dev`: it reuses the installed identity
# and API key instead of needing a fresh enrolment, and puts the service back afterwards.
#
# Not run through `cargo run`, because discovery needs root for raw-socket ARP and
# `sudo cargo run` would leave backend/target root-owned.
dev-daemon: daemon-build
	sudo $(DAEMON_BUILT) --server-url http://127.0.0.1:60072 --log-level debug

dev-ui:
	cd ui && npm run dev

# The dev Cloud for running the server setup wizard end to end against a stand-in customer
# machine (tools/self-hosted-host/host.sh). Online install commands it builds tell the server to
# check in here, at the address the stand-in machine reaches this Mac at.
dev-server-selfhosted:
	make generate-fixtures
	@export DATABASE_URL="postgresql://postgres:password@localhost:5432/scanopy" && \
	export SCANOPY_LICENSE_SERVER_URL="$$(tools/self-hosted-host/host.sh cloud-url)" && \
	export SCANOPY_PUBLIC_URL="$$SCANOPY_LICENSE_SERVER_URL" && \
	echo "Install commands will check in at $$SCANOPY_LICENSE_SERVER_URL" && \
	cd backend && $(OP_RUN) cargo run --bin server -- --log-level debug

# Asks which machine (Linux binary, Docker Compose or the Windows VM) and which local builds to
# load, starts the machine and the dev Cloud, then opens a shell on the machine to paste the
# wizard's command into. make selfhosted-host-down stops both.
selfhosted:
	@SCANOPY_BUILD_WRAPPER="$(SCANOPY_BUILD_WRAPPER)" tools/self-hosted-host/host.sh start

selfhosted-host-compose:
	@tools/self-hosted-host/host.sh up compose

selfhosted-host-binary:
	@tools/self-hosted-host/host.sh up binary

selfhosted-host-shell:
	@tools/self-hosted-host/host.sh shell

selfhosted-host-windows-shell:
	@tools/self-hosted-host/host.sh windows-shell

# Air-gapped: make selfhosted-host-copy DIR=path/to/scanopy, then make selfhosted-host-offline.
selfhosted-host-copy:
	@tools/self-hosted-host/host.sh copy "$(DIR)"

selfhosted-host-offline:
	@tools/self-hosted-host/host.sh offline

# Builds the scanopy CLI, plus any of daemon, server-binary and server-image, into the stand-in.
# Asks which unless WHAT names them, e.g. make selfhosted-host-load WHAT="daemon server-image".
selfhosted-host-load:
	@SCANOPY_BUILD_WRAPPER="$(SCANOPY_BUILD_WRAPPER)" tools/self-hosted-host/host.sh load $(WHAT)

selfhosted-host-down:
	@tools/self-hosted-host/host.sh down

dev-container:
	docker compose -f docker-compose.test.yml up

dev-container-rebuild:
	docker compose -f docker-compose.test.yml up --build --force-recreate

dev-container-rebuild-clean:
	docker compose -f docker-compose.test.yml build --no-cache
	docker compose -f docker-compose.test.yml up

dev-down:
	docker compose -f docker-compose.test.yml down --volumes --rmi local

# Topology harnesses. Both drive a real browser against a running dev stack
# (make dev-server + make dev-ui) and need SESSION_ID in the environment, taken
# from a logged-in browser session. topology-perf additionally wants a large
# dataset — see backend/scripts/seed-l2-perf.sql.
topology-perf:
	cd ui && $(SCANOPY_BUILD_WRAPPER) npm run test:topology-perf

topology-layout-eval:
	cd ui && $(SCANOPY_BUILD_WRAPPER) npm run test:topology-layout

test-unit:
	cd ui && npx vite-node scripts/export-daemon-field-defs.ts --output=../backend/src/tests/daemon-config-frontend-fields.json 2>/dev/null
	@echo "Running frontend tests..."
	cd ui && $(SCANOPY_BUILD_WRAPPER) npm test
	@echo "Running backend unit tests..."
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo test --lib

test:
	cd ui && npx vite-node scripts/export-daemon-field-defs.ts --output=../backend/src/tests/daemon-config-frontend-fields.json 2>/dev/null
	@echo "Running frontend tests..."
	cd ui && $(SCANOPY_BUILD_WRAPPER) npm test
	@echo "Running backend tests..."
	make dev-down
	rm -rf ./data/daemon_config/* ./data/daemon_serverpoll_config/*
	@export DATABASE_URL="postgresql://postgres:password@localhost:5432/scanopy_test" && \
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo test -- --nocapture --test-threads=1

# Run once in a new worktree, before its first build.
seed-target:
	@backend/scripts/seed-target.sh

format:
	@echo "Formatting Server..."
	cd backend && cargo fmt
	@echo "Formatting UI..."
	cd ui && npm run format
	@echo "All code formatted!"

lint:
	@echo "Linting Rust..."
	@# One clippy pass over both bins, the lib and every test target: the two --bin passes
	@# missed test code, which is how a broken tests/integration reached dev. `generate-fixtures`
	@# compiles the release workflow's fixture target, which a stale enum match broke unnoticed.
	cd backend && cargo fmt -- --check && $(SCANOPY_BUILD_WRAPPER) cargo clippy --workspace --all-targets --features generate-fixtures -- -D warnings
	@echo "Linting the OpenAPI spec..."
	@# Every documented field, union variant title and response body in the public spec. As a
	@# lib test it otherwise only ran inside the full `cargo test --lib`, so gaps reached CI.
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo test --lib openapi::lint
	@echo "Generating paraglide i18n..."
	cd ui && npx paraglide-js compile --outdir ./src/lib/paraglide --silent
	@echo "Linting UI..."
	@# `npm run lint` is `prettier --check . && eslint .`, so prettier already ran here.
	cd ui && $(SCANOPY_BUILD_WRAPPER) npm run lint && $(SCANOPY_BUILD_WRAPPER) npm run check
	@echo "Linting migrations..."
	@$(MAKE) lint-migrations

generate-types: generate-api-types generate-error-codes
	@echo "All types generated successfully"

generate-api-types:
	@echo "Exporting OpenAPI spec from backend..."
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo run --bin generate-openapi
	@echo "Generating TypeScript types from OpenAPI spec..."
	cd ui && $(SCANOPY_BUILD_WRAPPER) npm run generate:api
	@echo "TypeScript types exported to ui/src/lib/api/schema.d.ts"

generate-error-codes:
	@echo "Generating error codes from Rust enum..."
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo run --bin generate-error-codes
	@echo "Merging error messages into en.json..."
	cd ui && node scripts/merge-error-messages.js
	@echo "Error codes generated and merged"

generate-schema:
	@command -v tbls >/dev/null 2>&1 || { echo "Install tbls: brew install k1low/tap/tbls"; exit 1; }
	@rm -rf /tmp/tbls-schema && \
	tbls doc "postgres://postgres:password@localhost:5435/scanopy?sslmode=disable" /tmp/tbls-schema --er-format mermaid --exclude sqlx_migrations --force && \
	awk '/^```mermaid$$/,/^```$$/{if(!/^```/)print}' /tmp/tbls-schema/README.md > ui/static/schema.mermaid && \
	rm -rf /tmp/tbls-schema
	@echo "✅ Generated ui/static/schema.mermaid"

generate-messages:
	@echo "Generating i18n messages..."
	cd ui && npx paraglide-js compile --outdir ./src/lib/paraglide --silent
	@echo "Messages generated successfully"

# The generator links the whole backend crate, which also embeds files outside src/ (assets/,
# build.rs, Cargo.lock), so every file under backend/ counts as an input. A change anywhere reruns
# it; the rerun rewrites only fixtures whose content changed and fetches only new or moved logos.
# The stamp lives in the gitignored output dir, so deleting that dir forces a run, as does a
# missing logo cache record. The stamp is taken before the run, so an input edited mid-run
# triggers one more run next time.
FIXTURE_STAMP := ui/src/lib/data/.fixtures-stamp
LOGO_CACHE_RECORDS := ui/static/logos/catalog/.logo-cache.json
FIXTURE_INPUTS = $(shell find backend -path backend/target -prune -o -type f -print) \
	ui/scripts/generate-meta-messages.js ui/scripts/generate-email-icons.js messages/en.json

ifeq ($(FORCE),1)
.PHONY: $(FIXTURE_STAMP)
endif
ifneq ($(words $(wildcard $(LOGO_CACHE_RECORDS))),$(words $(LOGO_CACHE_RECORDS)))
.PHONY: $(FIXTURE_STAMP)
endif

# CI (GitHub sets CI=true) checks the committed logo catalog and downloads nothing.
LOGO_SYNC_ARG := $(if $(CI),--verify-logos,$(if $(filter 1,$(FORCE)),--force))

generate-fixtures: $(FIXTURE_STAMP)
	@echo "✅ Metadata fixtures in ui/src/lib/data/ are up to date"

$(FIXTURE_STAMP): $(FIXTURE_INPUTS)
	@echo "Generating metadata fixtures from backend..."
	@mkdir -p $(@D) && touch $@.next
	cd backend && $(SCANOPY_BUILD_WRAPPER) cargo run --bin generate-fixtures -- $(LOGO_SYNC_ARG)
	@echo "Syncing meta_* i18n keys into en.json..."
	cd ui && node scripts/generate-meta-messages.js
	@echo "Rendering the email icon tiles..."
	cd ui && node scripts/generate-email-icons.js
	@mv $@.next $@

refresh-vendored-data:
	@echo "Refreshing vendored data assets (IEEE MAC registries, disposable email domains)..."
	backend/scripts/refresh-vendored-data.sh
	@echo "✅ Vendored data refreshed. Rebuild to embed new data."

# Needs cargo-about: cargo install cargo-about --version 0.9.3 --locked --features cli
third-party-notices:
	@echo "Generating backend/THIRD-PARTY-NOTICES.txt..."
	$(SCANOPY_BUILD_WRAPPER) backend/scripts/third-party-notices.sh

# Forwards events in the account's default API version, as the live endpoint
# receives them. The server reads only the event envelope and fetches each
# object in its own version, so any version works; add --latest to see the
# newest shape.
stripe-webhook:
	stripe listen --forward-to http://localhost:60072/api/billing/webhooks

# Issue a signed license key.
#   make issue-license                        # Self-Hosted Standard, 365 days
#   make issue-license PLAN=plus              # a different plan tier
#   make issue-license PLAN=plus DAYS=90      # ...and a custom duration
#   make issue-license PLAN=                  # legacy key: no tier claim at all
# PLAN defaults to standard. Valid values are the LicensePlan variants (see
# backend/src/.../types LicensePlan) in kebab-case: standard, plus. Setting it empty
# omits the claim, which resolves to the grandfathered unlimited Commercial plan.
#
# The signing key is fetched at run time via LICENSE_SECRET_CMD "$LICENSE_SECRET_REF".
# For a 1Password-backed setup, add to ~/.zshrc (requires the `op` CLI, `brew install 1password-cli`):
#   export LICENSE_SECRET_CMD="op read"
#   export LICENSE_SECRET_REF="op://<vault>/<item>/<field>"
# e.g. LICENSE_SECRET_REF="op://Scanopy/License Signing Key/private key". Then `eval $(op signin)`
# once per session (or enable the 1Password desktop-app CLI integration) so `op read` is authorized.
issue-license:
	@if [ -z "$(LICENSE_SECRET_CMD)" ]; then \
		echo "Error: LICENSE_SECRET_CMD is not set."; \
		echo "  This is the command that prints the PEM to stdout given a reference."; \
		echo "  Add to ~/.zshrc:  export LICENSE_SECRET_CMD=\"op read\""; \
		exit 1; \
	fi
	@if [ -z "$(LICENSE_SECRET_REF)" ]; then \
		echo "Error: LICENSE_SECRET_REF is not set."; \
		echo "  This is the reference passed to LICENSE_SECRET_CMD."; \
		echo "  Add to ~/.zshrc:  export LICENSE_SECRET_REF=\"op://<vault>/<item>/<field>\""; \
		exit 1; \
	fi
	@cd backend && { \
		secret=$$($(LICENSE_SECRET_CMD) "$(LICENSE_SECRET_REF)") || { echo "Error: secret-fetch command failed."; exit 1; }; \
		[ -n "$$secret" ] || { echo "Error: secret-fetch returned an empty value."; exit 1; }; \
		SCANOPY_LICENSE_SIGNING_KEY="$$secret" $(SCANOPY_BUILD_WRAPPER) cargo run --bin license -- create --days $(DAYS) $(if $(PLAN),--plan $(PLAN)); \
	}

# Prompts for the effective date and documents, with each
# prefilled. EFFECTIVE and DOCUMENTS skip the matching prompt.
new-terms-update:
	@EFFECTIVE="$(EFFECTIVE)" DOCUMENTS="$(DOCUMENTS)" backend/scripts/new-terms-update.sh

clean:
	make clean-db
	docker compose down -v
	cd backend && cargo clean
	cd ui && rm -rf node_modules dist build .svelte-kit

install-dev-mac:
	@echo "Installing Rust toolchain..."
	rustup install stable
	rustup component add rustfmt clippy
	@echo "Installing Node.js dependencies..."
	cd ui && npm install
	@echo "Installing pre-commit hooks..."
	@command -v pre-commit >/dev/null 2>&1 || { \
		echo "Installing pre-commit via pip..."; \
		pip3 install pre-commit --break-system-packages || pip3 install pre-commit; \
	}
	pre-commit install
	pre-commit install --hook-type pre-push
	@echo "Development dependencies installed!"
	@echo "Note: Run 'source ~/.zshrc' to update your PATH, or restart your terminal"

install-dev-linux:
	@echo "Installing Rust toolchain..."
	rustup install stable
	rustup component add rustfmt clippy
	@echo "Installing Node.js dependencies..."
	cd ui && npm install
	@echo "Installing pre-commit hooks..."
	@command -v pre-commit >/dev/null 2>&1 || { \
		echo "Installing pre-commit via pip..."; \
		pip3 install pre-commit --break-system-packages || pip3 install pre-commit; \
	}
	pre-commit install
	pre-commit install --hook-type pre-push
	@echo ""
	@echo "Development dependencies installed!"

install-dev-windows:
	@echo "Installing native Windows development dependencies..."
	@echo "Installing Rust toolchain..."
	rustup install stable
	rustup component add rustfmt clippy
	@echo "Installing Node.js dependencies..."
	cd ui && npm install
	@echo ""
	@echo "Development dependencies installed!"
	@echo ""
	@echo "Tip: Install pre-commit for git hooks: pip install pre-commit"
	@echo "     Then run: pre-commit install && pre-commit install --hook-type pre-push"

# Plan management commands - set all organizations to a specific plan
set-plan-community:
	@echo "Setting all organizations to Community plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Community\", \"base_cents\": 0, \"rate\": \"Month\", \"trial_days\": 0, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": 1, \"included_sites\": 1, \"included_hosts\": null, \"included_orgs\": 1}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-free:
	@echo "Setting all organizations to Free plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Free\", \"base_cents\": 0, \"rate\": \"Month\", \"trial_days\": 0, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": 1, \"included_sites\": 1, \"included_hosts\": null, \"included_orgs\": null}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-starter:
	@echo "Setting all organizations to Starter plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Starter\", \"base_cents\": 0, \"rate\": \"Month\", \"trial_days\": 0, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": null, \"included_sites\": null, \"included_hosts\": null, \"included_orgs\": null}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-pro:
	@echo "Setting all organizations to Pro plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Pro\", \"base_cents\": 9999, \"rate\": \"Month\", \"trial_days\": 14, \"seat_cents\": null, \"site_cents\": 2500, \"host_cents\": null, \"included_seats\": 1, \"included_sites\": 3, \"included_hosts\": null, \"included_orgs\": null}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-business:
	@echo "Setting all organizations to Business plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Business\", \"base_cents\": 24999, \"rate\": \"Month\", \"trial_days\": 14, \"seat_cents\": 1500, \"site_cents\": 1500, \"host_cents\": null, \"included_seats\": 5, \"included_sites\": 15, \"included_hosts\": null, \"included_orgs\": null}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-enterprise:
	@echo "Setting all organizations to Enterprise plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Enterprise\", \"base_cents\": 0, \"rate\": \"Month\", \"trial_days\": 0, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": null, \"included_sites\": null, \"included_hosts\": null, \"included_orgs\": null}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-demo:
	@echo "Setting all organizations to Demo plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"Demo\", \"base_cents\": 0, \"rate\": \"Month\", \"trial_days\": 0, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": null, \"included_sites\": null, \"included_hosts\": null, \"included_orgs\": null}'::jsonb, plan_status = 'active'"
	@echo "Done!"

# Values mirror get_self_hosted_standard_plan / get_self_hosted_plus_plan in
# backend/src/server/billing/plans.rs. A self-hosted server with a valid license
# key reconciles org plans to the key's tier on boot, overwriting these.
set-plan-self-hosted-standard:
	@echo "Setting all organizations to Self-Hosted Standard plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"SelfHostedStandard\", \"base_cents\": 400000, \"rate\": \"Year\", \"trial_days\": 14, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": 25, \"included_sites\": 50, \"included_hosts\": null, \"included_orgs\": 1}'::jsonb, plan_status = 'active'"
	@echo "Done!"

set-plan-self-hosted-plus:
	@echo "Setting all organizations to Self-Hosted Plus plan..."
	@docker exec -t scanopy-postgres psql -U postgres -d scanopy -c \
		"UPDATE organizations SET plan = '{\"type\": \"SelfHostedPlus\", \"base_cents\": 700000, \"rate\": \"Year\", \"trial_days\": 14, \"seat_cents\": null, \"site_cents\": null, \"host_cents\": null, \"included_seats\": 50, \"included_sites\": 100, \"included_hosts\": null, \"included_orgs\": 1}'::jsonb, plan_status = 'active'"
	@echo "Done!"

# Test Environments

# The seeding SQL is a pure function of these files, but generating it builds the whole crate
# with the snmp-sim feature. The SQL is cached under a hash of their on-disk contents
# (uncommitted edits included) and regenerated only when one of them changes.
SNMP_CREDENTIALS_INPUTS := backend/src/daemon/discovery/integration/snmp/sim \
	backend/src/server/credentials/impl/types \
	backend/src/bin/generate-snmp-fixtures.rs
SNMP_CREDENTIALS_CACHE := tools/snmp/.cache

snmp-seed-credentials:
	@echo "Seeding SNMP simulation credentials..."
	@key=$$(find $(SNMP_CREDENTIALS_INPUTS) -type f | LC_ALL=C sort | xargs shasum | shasum | cut -c1-16); \
	sql=$(SNMP_CREDENTIALS_CACHE)/credentials-$$key.sql; \
	if [ -s $$sql ]; then \
		echo "Sim definitions unchanged; using $$sql"; \
	else \
		echo "Sim definitions changed; regenerating the SQL (slow)..."; \
		mkdir -p $(SNMP_CREDENTIALS_CACHE); \
		(cd backend && $(SCANOPY_BUILD_WRAPPER) cargo run --quiet --bin generate-snmp-fixtures --features snmp-sim -- --credentials) > $$sql.tmp \
			|| { rm -f $$sql.tmp; exit 1; }; \
		rm -f $(SNMP_CREDENTIALS_CACHE)/credentials-*.sql; \
		mv $$sql.tmp $$sql; \
	fi; \
	docker exec -i scanopy-postgres psql -U postgres -d scanopy -v ON_ERROR_STOP=1 < $$sql
	@echo ""
	@echo "Assigned to every network in the database. If 'networks' reads 0 above,"
	@echo "create a network first — nothing was seeded."

snmp-fixtures:
	tools/snmp/snmp-test-env.sh fixtures

snmp-deploy:
	tools/snmp/snmp-test-env.sh deploy
	@$(MAKE) snmp-verify

snmp-verify:
	tools/snmp/snmp-test-env.sh verify

snmp-status:
	tools/snmp/snmp-test-env.sh status

ssh-lab-deploy:
	tools/ssh/ssh-test-env.sh deploy
	@$(MAKE) ssh-lab-verify

ssh-lab-verify:
	tools/ssh/ssh-test-env.sh verify

ssh-lab-status:
	tools/ssh/ssh-test-env.sh status

ssh-lab-rotate-hostkey:
	tools/ssh/ssh-test-env.sh rotate-hostkey $(IP)

wol-lab-provision:
	tools/wol/provision.sh all

wol-lab-listener:
	tools/wol/provision.sh listener

wol-lab-sleep:
	tools/wol/wol-test-env.sh sleep

wol-lab-hibernate:
	tools/wol/wol-test-env.sh sleep --hibernate

wol-lab-verify:
	tools/wol/wol-test-env.sh verify $(ADDR) $(PORT)

wol-lab-status:
	tools/wol/wol-test-env.sh status

wol-lab-log:
	tools/wol/wol-test-env.sh listener-log

libvirt-lab-provision:
	tools/libvirt/provision.sh

libvirt-lab-status:
	tools/libvirt/libvirt-test-env.sh status

# Records the inventory script's output from the lab, through the daemon's own code, as parse fixtures.
libvirt-lab-capture:
	cd backend && ~/.claude/scanopy/heavy cargo test --lib -- --ignored libvirt::lab_tests::capture --nocapture

dcp-start:
	tools/dcp/dcp-test-env.sh start

dcp-stop:
	tools/dcp/dcp-test-env.sh stop

dcp-verify:
	tools/dcp/dcp-test-env.sh verify

dcp-status:
	tools/dcp/dcp-test-env.sh status

docker-proxy-up:
	tools/docker-proxy/docker-proxy-test-env.sh up

docker-proxy-up-tls:
	tools/docker-proxy/docker-proxy-test-env.sh up --tls

docker-proxy-down:
	tools/docker-proxy/docker-proxy-test-env.sh down

docker-proxy-status:
	tools/docker-proxy/docker-proxy-test-env.sh status

podman-proxy-up:
	tools/podman-proxy/podman-proxy-test-env.sh up

podman-proxy-up-tls:
	tools/podman-proxy/podman-proxy-test-env.sh up --tls

podman-proxy-down:
	tools/podman-proxy/podman-proxy-test-env.sh down

podman-proxy-status:
	tools/podman-proxy/podman-proxy-test-env.sh status

unifi-status:
	tools/unifi/unifi-test-env.sh status

unifi-capture:
	tools/unifi/unifi-test-env.sh capture

podman-workload-up:
	tools/podman-proxy/podman-proxy-test-env.sh workload up

podman-workload-down:
	tools/podman-proxy/podman-proxy-test-env.sh workload down

PODMAN_VERSION ?= v5.8.9

podman-lab-up: podman-lab-down
	tools/podman-proxy/podman-proxy-test-env.sh lab up --podman-version $(PODMAN_VERSION)
	tools/podman-proxy/podman-proxy-test-env.sh up --read-only --upstream 127.0.0.1:2379

podman-lab-down:
	tools/podman-proxy/podman-proxy-test-env.sh down
	tools/podman-proxy/podman-proxy-test-env.sh lab down
