# Common development tasks. Run `make` or `make help` to list them.

CARGO ?= cargo
# Extra arguments for `make run`, e.g. make run ARGS="clean --dry-run"
ARGS ?=
# Install prefix for `make install`; empty means cargo's default (~/.cargo).
PREFIX ?=

.DEFAULT_GOAL := help
.PHONY: help build release test fmt fmt-check lint check test-net doc run install uninstall clean

help: ## List the targets
	@grep -E '^[a-zA-Z_-]+:.*## ' $(MAKEFILE_LIST) \
		| awk 'BEGIN {FS = ":.*## "} {printf "  %-10s %s\n", $$1, $$2}'

build: ## Debug build of the workspace
	$(CARGO) build --workspace

release: ## Optimised build; binary at target/release/hx
	$(CARGO) build --release -p hx

test: ## Run every test in the workspace
	$(CARGO) test --workspace

fmt: ## Format all code
	$(CARGO) fmt --all

fmt-check: ## Fail if any code is not formatted
	$(CARGO) fmt --all --check

lint: ## Clippy on all targets, warnings are errors
	$(CARGO) clippy --workspace --all-targets -- -D warnings

check: fmt-check lint test ## The commit gate: fmt-check, lint and test

test-net: ## Leak tests of hx shuttle in Linux VMs (needs Lima and cargo-zigbuild)
	./scripts/test_net.py

doc: ## Build API docs for the workspace crates
	$(CARGO) doc --workspace --no-deps

run: ## Run hx with ARGS, e.g. make run ARGS="clean --dry-run"
	$(CARGO) run -q -p hx -- $(ARGS)

install: ## Install hx with cargo (PREFIX=dir to choose where)
	$(CARGO) install --locked --path crates/hx $(if $(PREFIX),--root $(PREFIX))

uninstall: ## Remove an hx installed by `make install`
	$(CARGO) uninstall hx $(if $(PREFIX),--root $(PREFIX))

clean: ## Remove build output (target/)
	$(CARGO) clean
