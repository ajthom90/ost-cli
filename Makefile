VERSION ?= dev
CARGO ?= cargo
BIN := target/release/ost-cli

# Release targets (built with cargo-zigbuild; see .goreleaser.yaml).
TARGETS := \
	x86_64-unknown-linux-musl \
	aarch64-unknown-linux-musl \
	x86_64-pc-windows-gnu \
	aarch64-pc-windows-gnullvm \
	x86_64-apple-darwin \
	aarch64-apple-darwin \
	armv7-unknown-linux-musleabihf \
	x86_64-unknown-freebsd

export OST_CLI_VERSION := $(VERSION)
export MACOSX_DEPLOYMENT_TARGET ?= 11.0

.PHONY: build test vet fmt lint cross universal clean

build:
	$(CARGO) build --release --locked
	cp $(BIN) ost-cli

test:
	$(CARGO) test --locked

# Static checks (the Rust counterpart of `go vet`).
vet: lint

lint:
	$(CARGO) fmt --check
	$(CARGO) clippy --locked --all-targets -- -D warnings

fmt:
	$(CARGO) fmt

# Cross-compile every release target into dist/. Needs zig + cargo-zigbuild
# and `rustup target add $(TARGETS)`. Apple targets need macOS (Security framework).
cross:
	@mkdir -p dist
	@for t in $(TARGETS); do \
		case $$t in *apple*) [ "$$(uname)" = Darwin ] || { echo "skip $$t (needs macOS)"; continue; } ;; esac; \
		echo "building $$t"; \
		$(CARGO) zigbuild --release --locked --target $$t || exit 1; \
		ext=""; case $$t in *windows*) ext=".exe" ;; esac; \
		cp "target/$$t/release/ost-cli$$ext" "dist/ost-cli_$$t$$ext"; \
	done
	@$(MAKE) universal

# macOS universal (arm64 + x86_64). Requires lipo (Xcode CLT on macOS).
universal:
	@mkdir -p dist
	@if ! command -v lipo >/dev/null 2>&1; then \
		echo "lipo not found; skip universal binary (install Xcode CLT on macOS)"; \
	else \
		for t in aarch64-apple-darwin x86_64-apple-darwin; do \
			test -f dist/ost-cli_$$t || { $(CARGO) zigbuild --release --locked --target $$t && cp target/$$t/release/ost-cli dist/ost-cli_$$t; } || exit 1; \
		done; \
		echo "building dist/ost-cli_darwin_universal"; \
		lipo -create -output dist/ost-cli_darwin_universal dist/ost-cli_aarch64-apple-darwin dist/ost-cli_x86_64-apple-darwin; \
		lipo -info dist/ost-cli_darwin_universal; \
	fi

clean:
	$(CARGO) clean
	rm -rf ost-cli dist
