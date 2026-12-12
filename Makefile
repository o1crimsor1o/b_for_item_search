# B for Brahmin Item Search
#
#   make                    build both Linux binaries and both Windows installers
#   make linux              build the Linux GUI and TUI
#   make linux-gui          build the Linux GUI
#   make linux-tui          build the Linux TUI
#   make win                build both Windows installers
#   make win-gui            build the Windows GUI installer
#   make win-tui            build the Windows TUI installer
#   make install install-tui  install both prebuilt Linux clients under PREFIX
#   make deb / rpm / aur    build a Debian, Fedora or Arch package of the committed HEAD into dist/
#
# Build as your user first. Install targets only copy current build outputs.

PREFIX  ?= /usr/local
BINDIR  ?= $(PREFIX)/bin
DATADIR ?= $(PREFIX)/share
MANDIR  ?= $(DATADIR)/man
DESTDIR ?=
# Extra arguments for cargo, e.g. CARGO_ARGS=--frozen for packaging.
CARGO_ARGS ?=
TAURI_CLI ?= cargo tauri
MAKENSIS ?= makensis

APP      := b-for-item-search
TAURI    := src-tauri
GUI      := $(APP)-gui
BIN      := $(TAURI)/target/release/$(GUI)
TUI_BIN  := $(TAURI)/target/release/$(APP)-tui
MANPAGE  := docs/$(APP).1
DESKTOP  := packaging/linux/$(GUI).desktop
ICONS    := 32x32:32x32.png 64x64:64x64.png 128x128:128x128.png 256x256:128x128@2x.png

INSTALLED := $(BINDIR)/$(GUI) $(MANDIR)/man1/$(APP).1 $(MANDIR)/man1/$(GUI).1 $(DATADIR)/applications/$(GUI).desktop \
	$(foreach i,$(ICONS),$(DATADIR)/icons/hicolor/$(firstword $(subst :, ,$(i)))/apps/$(GUI).png)

WIN_TARGET     := x86_64-pc-windows-msvc
WIN_TUI        := $(TAURI)/target/$(WIN_TARGET)/release/$(APP)-tui.exe
WIN_BUNDLE_DIR := $(TAURI)/target/$(WIN_TARGET)/release/bundle/nsis
VERSION        := $(shell sed -n 's/^version = "\([^"]*\)"/\1/p' $(TAURI)/Cargo.toml | head -n1)
WIN_GUI_SETUP  := $(WIN_BUNDLE_DIR)/B for Item Search_$(VERSION)_x64-setup.exe
WIN_TUI_SETUP  := $(WIN_BUNDLE_DIR)/$(APP)-tui_$(VERSION)_x64-setup.exe
WIN_TUI_SCRIPT := packaging/windows/tui.nsi

SOURCES := $(shell find $(TAURI)/src $(TAURI)/capabilities ui -type f) \
	$(TAURI)/Cargo.toml $(TAURI)/Cargo.lock $(TAURI)/build.rs $(TAURI)/tauri.conf.json

.PHONY: all linux linux-gui linux-tui win win-gui win-tui build gui tui tui-win \
	install install-tui uninstall uninstall-tui deb rpm aur test lint clean check-tauri check-win check-nsis check-win-tools help

.NOTPARALLEL: win

all: linux win

linux: linux-gui linux-tui

build gui linux-gui: $(BIN)

# `cargo tauri build` (not plain `cargo build`) embeds the UI and turns on release-only protections such as the CSP.
$(BIN): $(SOURCES)
	@$(MAKE) --no-print-directory check-tauri
	cd $(TAURI) && $(TAURI_CLI) build --no-bundle $(if $(CARGO_ARGS),-- $(CARGO_ARGS))
	@test -x $@
	@touch $@   # cargo may leave an unchanged binary's mtime alone; keep make's view current

tui linux-tui: $(TUI_BIN)

$(TUI_BIN): $(SOURCES)
	cd $(TAURI) && cargo build --release --no-default-features --features tui --bin $(APP)-tui $(CARGO_ARGS)
	@touch $@

tui-win: win-tui

win-tui: check-nsis $(WIN_TUI)
	@mkdir -p "$(WIN_BUNDLE_DIR)"
	$(MAKENSIS) -DINPUT_FILE="$(abspath $(WIN_TUI))" -DOUTPUT_FILE="$(abspath $(WIN_TUI_SETUP))" -DAPP_VERSION="$(VERSION)" "$(WIN_TUI_SCRIPT)"
	@test -s "$(WIN_TUI_SETUP)"
	@ls -1 "$(WIN_TUI_SETUP)"

$(WIN_TUI): $(SOURCES) | check-win-tools
	cd $(TAURI) && cargo xwin build --release --target $(WIN_TARGET) --no-default-features --features tui --bin $(APP)-tui $(CARGO_ARGS)
	@test -s $@
	@touch $@

install-tui:
	@test -x $(TUI_BIN) || { echo "Run 'make linux-tui' as your user first."; exit 1; }
	@$(MAKE) --no-print-directory -q tui || { echo "Run 'make linux-tui' as your user to rebuild."; exit 1; }
	install -Dm755 $(TUI_BIN) $(DESTDIR)$(BINDIR)/$(APP)-tui
	install -Dm644 $(MANPAGE) $(DESTDIR)$(MANDIR)/man1/$(APP)-tui.1

uninstall-tui:
	rm -f $(DESTDIR)$(BINDIR)/$(APP)-tui $(DESTDIR)$(MANDIR)/man1/$(APP)-tui.1

install:
	@test -x $(BIN) || { echo "No build found. Run 'make linux-gui' as your user first, then 'sudo make install'."; exit 1; }
	@$(MAKE) --no-print-directory -q build || { echo "The build is out of date. Run 'make linux-gui' as your user first, then 'sudo make install'."; exit 1; }
	install -Dm755 $(BIN) $(DESTDIR)$(BINDIR)/$(GUI)
	install -Dm644 $(MANPAGE) $(DESTDIR)$(MANDIR)/man1/$(APP).1
	install -Dm644 $(MANPAGE) $(DESTDIR)$(MANDIR)/man1/$(GUI).1
	install -Dm644 $(DESKTOP) $(DESTDIR)$(DATADIR)/applications/$(GUI).desktop
	$(foreach i,$(ICONS),install -Dm644 $(TAURI)/icons/$(lastword $(subst :, ,$(i))) \
		$(DESTDIR)$(DATADIR)/icons/hicolor/$(firstword $(subst :, ,$(i)))/apps/$(GUI).png;)

uninstall:
	rm -f $(addprefix $(DESTDIR),$(INSTALLED))

win: win-gui win-tui

win-gui: check-win
	cd $(TAURI) && $(TAURI_CLI) build --runner cargo-xwin --target $(WIN_TARGET) --bundles nsis $(if $(CARGO_ARGS),-- $(CARGO_ARGS))
	@test -s "$(WIN_GUI_SETUP)"
	@ls -1 "$(WIN_GUI_SETUP)"

test:
	cd $(TAURI) && cargo test --features tui

lint:
	cd $(TAURI) && cargo fmt --check && cargo clippy --all-targets --features tui -- -D warnings

clean:
	cd $(TAURI) && cargo clean

check-tauri:
	@$(TAURI_CLI) --version >/dev/null 2>&1 || { echo "Tauri CLI unavailable ($(TAURI_CLI)). On Arch, install cargo-tauri. For a Cargo-managed CLI, run: cargo install tauri-cli --version '~2.13' --locked"; exit 1; }

check-win: check-tauri check-win-tools check-nsis

check-win-tools:
	@command -v cargo-xwin >/dev/null || { echo "cargo-xwin missing (see README: Building the Windows installers on Linux)"; exit 1; }
	@rustup target list --installed 2>/dev/null | grep -qx $(WIN_TARGET) || { echo "Rust target missing: rustup target add $(WIN_TARGET)"; exit 1; }

check-nsis:
	@command -v $(MAKENSIS) >/dev/null || { echo "makensis missing: install NSIS built for x86 (see README)"; exit 1; }

deb rpm aur:
	PACKAGE=$(APP) VERSION="$(VERSION)" RPM_SPEC=packaging/rpm/$(APP).spec PKGBUILD=packaging/arch/PKGBUILD \
		FETCH="cd $(TAURI) && cargo fetch --locked" sh packaging/build-package.sh $@

help:
	@sed -n '3,11p' Makefile | sed 's/^# *//'
