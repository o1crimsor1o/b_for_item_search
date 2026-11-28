# B for Brahmin Item Search
#
#   make                 build the Linux binary
#   sudo make install    install it (and the man page) under PREFIX, default /usr/local
#   make win             build the Windows setup .exe (cross-compiled; see README)
#
# Build as your user first: `sudo make install` only copies files when the build is up to date,
# so cargo never runs as root.

PREFIX  ?= /usr/local
BINDIR  ?= $(PREFIX)/bin
MANDIR  ?= $(PREFIX)/share/man
DESTDIR ?=

APP      := inventory-viewer
TAURI    := src-tauri
BIN      := $(TAURI)/target/release/$(APP)
MANPAGE  := docs/$(APP).1

WIN_TARGET     := x86_64-pc-windows-msvc
WIN_BUNDLE_DIR := $(TAURI)/target/$(WIN_TARGET)/release/bundle/nsis

SOURCES := $(shell find $(TAURI)/src $(TAURI)/capabilities ui -type f) \
	$(TAURI)/Cargo.toml $(TAURI)/Cargo.lock $(TAURI)/build.rs $(TAURI)/tauri.conf.json

.PHONY: all build install uninstall win test lint clean check-tauri check-win help

all: build

build: $(BIN)

# `cargo tauri build` (not plain `cargo build`) embeds the UI and turns on release-only protections such as the CSP.
$(BIN): $(SOURCES)
	@$(MAKE) --no-print-directory check-tauri
	cd $(TAURI) && cargo tauri build --no-bundle
	@touch $@   # cargo may leave an unchanged binary's mtime alone; keep make's view current

install:
	@test -x $(BIN) || { echo "No build found. Run 'make' as your user first, then 'sudo make install'."; exit 1; }
	@$(MAKE) --no-print-directory -q build || { echo "The build is out of date. Run 'make' as your user first, then 'sudo make install'."; exit 1; }
	install -Dm755 $(BIN) $(DESTDIR)$(BINDIR)/$(APP)
	install -Dm644 $(MANPAGE) $(DESTDIR)$(MANDIR)/man1/$(APP).1

uninstall:
	rm -f $(DESTDIR)$(BINDIR)/$(APP) $(DESTDIR)$(MANDIR)/man1/$(APP).1

win: check-win
	cd $(TAURI) && cargo tauri build --runner cargo-xwin --target $(WIN_TARGET) --bundles nsis
	@echo
	@echo "Windows installer:"
	@ls -1 $(WIN_BUNDLE_DIR)/*-setup.exe

test:
	cd $(TAURI) && cargo test

lint:
	cd $(TAURI) && cargo fmt --check && cargo clippy --all-targets -- -D warnings

clean:
	cd $(TAURI) && cargo clean

check-tauri:
	@cargo tauri --version >/dev/null 2>&1 || { echo "Tauri CLI missing: cargo install tauri-cli --version '~2.13' --locked"; exit 1; }

check-win: check-tauri
	@command -v cargo-xwin >/dev/null || { echo "cargo-xwin missing (see README: Building the Windows installer on Linux)"; exit 1; }
	@command -v makensis >/dev/null || { echo "makensis missing: install NSIS built for x86 (see README)"; exit 1; }
	@rustup target list --installed 2>/dev/null | grep -qx $(WIN_TARGET) || { echo "Rust target missing: rustup target add $(WIN_TARGET)"; exit 1; }

help:
	@sed -n '3,6p' Makefile | sed 's/^# *//'
