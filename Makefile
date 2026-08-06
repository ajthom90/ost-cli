VERSION ?= dev
LDFLAGS := -s -w -X main.version=$(VERSION)

.PHONY: build test vet cross universal clean

build:
	CGO_ENABLED=0 go build -ldflags "$(LDFLAGS)" -o ost-cli ./cmd/ost-cli

test:
	go test ./...

vet:
	go vet ./...

cross:
	@mkdir -p dist
	@for pair in windows/amd64 windows/arm64 darwin/amd64 darwin/arm64 linux/amd64 linux/arm64; do \
		os=$${pair%/*}; arch=$${pair#*/}; \
		ext=""; [ "$$os" = "windows" ] && ext=".exe"; \
		out="dist/ost-cli_$${os}_$${arch}$${ext}"; \
		echo "building $$out"; \
		CGO_ENABLED=0 GOOS=$$os GOARCH=$$arch go build -ldflags "$(LDFLAGS)" -o "$$out" ./cmd/ost-cli; \
	done
	@$(MAKE) universal

# macOS universal (arm64 + amd64). Requires lipo (Xcode CLT on macOS).
# Entire body is one shell so "skip" actually skips on Linux CI.
universal:
	@mkdir -p dist
	@if ! command -v lipo >/dev/null 2>&1; then \
		echo "lipo not found; skip universal binary (install Xcode CLT on macOS)"; \
	else \
		test -f dist/ost-cli_darwin_arm64 || CGO_ENABLED=0 GOOS=darwin GOARCH=arm64 go build -ldflags "$(LDFLAGS)" -o dist/ost-cli_darwin_arm64 ./cmd/ost-cli; \
		test -f dist/ost-cli_darwin_amd64 || CGO_ENABLED=0 GOOS=darwin GOARCH=amd64 go build -ldflags "$(LDFLAGS)" -o dist/ost-cli_darwin_amd64 ./cmd/ost-cli; \
		echo "building dist/ost-cli_darwin_universal"; \
		lipo -create -output dist/ost-cli_darwin_universal dist/ost-cli_darwin_arm64 dist/ost-cli_darwin_amd64; \
		lipo -info dist/ost-cli_darwin_universal; \
	fi

clean:
	rm -rf ost-cli dist
