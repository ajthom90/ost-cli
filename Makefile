VERSION ?= dev
LDFLAGS := -s -w -X main.version=$(VERSION)

.PHONY: build test vet cross clean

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

clean:
	rm -rf ost-cli dist
