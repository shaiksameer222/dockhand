.PHONY: dev build build-web build-rust test test-rust test-web check clean

dev:
	@echo "Start backend (cargo run -- serve) and frontend (cd web && npm run dev) in separate terminals"
	cargo run -p dockhand-server -- serve --dev

build-web:
	cd web && npm ci --prefer-offline && npm run build

build-rust:
	DOCKHAND_WEB_BUILD=skip cargo build --release --locked

build: build-web
	DOCKHAND_WEB_BUILD=skip cargo build --release

test-rust:
	DOCKHAND_WEB_BUILD=skip cargo test --workspace

test-web:
	cd web && npm run typecheck && npm run test

test: test-rust test-web

check:
	DOCKHAND_WEB_BUILD=skip cargo check --workspace

clean:
	cargo clean
	rm -rf web/dist
