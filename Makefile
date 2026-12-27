# /mnt/e builds are slow and large, so the target folder stays on the Linux disk.
export CARGO_TARGET_DIR ?= $(HOME)/.cache/cargo-target/qfm
BIN_DIR ?= $(HOME)/.local/bin

.PHONY: help build test test-tui lint install deb screenshot

.DEFAULT_GOAL := help

help: ## Show this help
	@awk -F ':.*## ' '/^[a-z-]+:.*## / { printf "  %-10s %s\n", $$1, $$2 }' $(MAKEFILE_LIST)

build: ## Build the release binary
	cargo build --release

test: ## Run the unit tests
	cargo test

test-tui: build ## Drive the binary in a PTY
	python3 tests/tui_test.py $(CARGO_TARGET_DIR)/release/qfm

lint: ## Check format and run clippy
	cargo fmt --check
	cargo clippy --all-targets -- -D warnings

install: build ## Copy qfm to ~/.local/bin
	install -D -m 755 $(CARGO_TARGET_DIR)/release/qfm $(BIN_DIR)/qfm

deb: ## Build a Debian package with a static binary
	bash packaging/build-deb.sh $(CARGO_TARGET_DIR)

screenshot: build ## Draw docs/screenshot.svg from the real program
	python3 tools/screenshot.py $(CARGO_TARGET_DIR)/release/qfm docs/screenshot.svg
