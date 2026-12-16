CARGO ?= cargo

FLATPAK_ID := org.phenakistiscope.Phenakistiscope
FLATPAK_MANIFEST := packaging/flatpak/$(FLATPAK_ID).yml
FLATPAK_BUNDLE := dist/phenakistiscope.flatpak
FLATPAK_RUNTIME_REPO := https://flathub.org/repo/flathub.flatpakrepo
CARGO_SOURCES := packaging/flatpak/cargo-sources.json
# flatpak-cargo-generator, pinned to a commit and checked against its hash.
CARGO_GENERATOR := dist/flatpak-cargo-generator.py
CARGO_GENERATOR_COMMIT := 41c20aa10819cdb2a4f3ca171758a96d1955c018
CARGO_GENERATOR_SHA256 := 0a2db6be87d75910facef28ab46d4d6460802e8419ab850d0caa6a364d26b380
WIKI_DIR ?= dist/wiki

.PHONY: check fmt fmt-check lint test build bench wiki flatpak flatpak-sources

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

# Times the scan of a 1,000-file library: docs/technical/performance.md.
bench:
	$(CARGO) run --release --locked -p media-library --example scan_benchmark

# The GitHub wiki, generated from the Markdown docs. Fails on a broken link.
wiki:
	python3 scripts/docs_to_wiki.py $(WIKI_DIR)

# The Flatpak targets need flatpak-builder and uv: run them inside the CI
# container, as docs/technical/ci-cd.md#continuous-delivery shows.
flatpak: flatpak-sources
	flatpak-builder --force-clean --disable-rofiles-fuse --ccache \
		--install-deps-from=flathub --repo=dist/flatpak-repo \
		dist/flatpak-build $(FLATPAK_MANIFEST)
	flatpak build-bundle --runtime-repo=$(FLATPAK_RUNTIME_REPO) \
		dist/flatpak-repo $(FLATPAK_BUNDLE) $(FLATPAK_ID)

# flatpak-builder has no network access, so every crate in Cargo.lock is listed
# as a download. Regenerated only when Cargo.lock changes.
flatpak-sources: $(CARGO_SOURCES)

$(CARGO_SOURCES): Cargo.lock $(CARGO_GENERATOR)
	uv run --quiet --with aiohttp==3.14.5 --with tomlkit==0.15.3 \
		--script $(CARGO_GENERATOR) Cargo.lock -o $@

$(CARGO_GENERATOR):
	mkdir -p $(@D)
	curl -fsSL -o $@.tmp https://raw.githubusercontent.com/flatpak/flatpak-builder-tools/$(CARGO_GENERATOR_COMMIT)/cargo/flatpak-cargo-generator.py
	echo '$(CARGO_GENERATOR_SHA256)  $@.tmp' | sha256sum --check --quiet
	mv $@.tmp $@
