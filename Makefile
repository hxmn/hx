# Common development tasks. Run `make` or `make help` to list them.

CARGO ?= cargo
# Extra arguments for `make run`, e.g. make run ARGS="clean --dry-run"
ARGS ?=
# Install prefix for `make install`; empty means cargo's default (~/.cargo).
PREFIX ?=

.DEFAULT_GOAL := help
.PHONY: help setup build release format format-check lint clippy conventions deny dist \
	audit test test-all e2e e2e-all test-net check run install uninstall docs docs-build clean

help: ## List the targets
	@grep -E '^[a-zA-Z0-9_-]+:.*## ' $(MAKEFILE_LIST) \
		| awk 'BEGIN {FS = ":.*## "} {printf "  %-12s %s\n", $$1, $$2}'

setup: ## Install what development needs (rustup and uv must be there)
	./scripts/setup.py

build: ## Debug build of the workspace
	$(CARGO) build --locked --workspace

release: ## Optimised build; binary at target/release/hx
	$(CARGO) build --locked --release -p hx

dist: ## Build the release archives this machine can build
	./scripts/dist.py

format: ## Format all code
	$(CARGO) fmt --all

format-check: ## Fail if any code is not formatted
	$(CARGO) fmt --all --check

lint: clippy conventions deny ## Every lint, warnings are errors

clippy: ## Clippy on all targets
	CARGO_BUILD_WARNINGS=deny $(CARGO) clippy --locked --workspace --all-targets --all-features

conventions: ## Check the rules of docs/CONVENTIONS.md that a script can check
	./scripts/check_conventions.py

deny: ## Check the licenses, sources and versions of the dependencies
	$(CARGO) deny --locked check --allow no-license-field bans licenses sources

audit: ## Check the dependencies for published vulnerabilities (needs the network)
	$(CARGO) deny --locked check advisories

test: ## Run the fast unit tests, which are all of them
	$(CARGO) test --locked --workspace --lib
	$(CARGO) test --locked --workspace --bins

test-all: ## Run every unit test and documentation test
	$(CARGO) test --locked --workspace --lib -- --include-ignored
	$(CARGO) test --locked --workspace --bins -- --include-ignored
	$(CARGO) test --locked --workspace --doc

e2e: ## Run the end-to-end tests that need no VM
	$(CARGO) test --locked --workspace --test '*'

e2e-all: test-net ## Run every end-to-end test
	$(CARGO) test --locked --workspace --test '*' -- --include-ignored

test-net: ## Leak tests of hx shuttle in Linux VMs (needs Lima and cargo-zigbuild)
	./scripts/test_net.py

check: format-check lint docs-build test-all e2e ## The commit gate: everything but the VMs

run: ## Run hx with ARGS, e.g. make run ARGS="clean --dry-run"
	$(CARGO) run --locked -q -p hx -- $(ARGS)

install: ## Install hx and its shell completions (PREFIX=dir to choose where)
	./scripts/install.py $(if $(PREFIX),--prefix $(PREFIX))

uninstall: ## Remove what `make install` installed
	./scripts/install.py --uninstall $(if $(PREFIX),--prefix $(PREFIX))

docs: ## Build the API docs and open them in a browser
	$(CARGO) doc --locked --workspace --no-deps --open

docs-build: ## Build the API docs, warnings are errors
	RUSTDOCFLAGS="-D warnings" $(CARGO) doc --locked --workspace --no-deps

clean: ## Remove build output (target/)
	$(CARGO) clean
