CARGO ?= cargo

.PHONY: check fmt fmt-check lint test build

check: lint test

fmt:
	$(CARGO) fmt --all

fmt-check:
	$(CARGO) fmt --all --check

lint: fmt-check
	$(CARGO) clippy --workspace --all-targets --locked -- -D warnings

test:
	$(CARGO) test --workspace --locked

build:
	$(CARGO) build --workspace --release --locked
