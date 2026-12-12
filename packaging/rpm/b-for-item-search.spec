Name:           b-for-item-search
Version:        0.11.1
Release:        1%{?dist}
Summary:        Fallout 76 inventory comparison for desktop and terminal
License:        MIT
URL:            https://github.com/o1crimsor1o/b_for_item_search
Source0:        %{name}-%{version}.tar.gz
ExclusiveArch:  x86_64

BuildRequires:  gcc
BuildRequires:  make
BuildRequires:  pkgconf-pkg-config
BuildRequires:  pkgconfig(gtk+-3.0)
BuildRequires:  pkgconfig(librsvg-2.0)
BuildRequires:  pkgconfig(wayland-client)
BuildRequires:  pkgconfig(webkit2gtk-4.1)
Requires:       hicolor-icon-theme
Requires:       xdg-desktop-portal
Requires:       xdg-utils
Recommends:     xdg-desktop-portal-gtk

# The release profile already strips the executables.
%global debug_package %{nil}

%description
Compare Invent-O-Matic inventory and stash exports across characters.
Includes the desktop application, a keyboard-driven terminal client,
and tools to import, export, and back up snapshots.

%prep
%autosetup

%build
%make_build linux CARGO_ARGS=--frozen

%install
make install install-tui DESTDIR="%{buildroot}" PREFIX=%{_prefix} BINDIR=%{_bindir} DATADIR=%{_datadir} MANDIR=%{_mandir}

%check
cd src-tauri
cargo test --frozen --features tui

%files
%license LICENSE
%doc README.md CHANGELOG.md
%{_bindir}/b-for-item-search-gui
%{_bindir}/b-for-item-search-tui
%{_datadir}/applications/b-for-item-search-gui.desktop
%{_datadir}/icons/hicolor/*/apps/b-for-item-search-gui.png
%{_mandir}/man1/b-for-item-search*.1*

%changelog
* Thu Dec 03 2026 o1CRiMSON1o <166033026+o1crimsor1o@users.noreply.github.com> - 0.11.1-1
- Use the shared Brahmin family name and icons.

* Tue Dec 01 2026 o1CRiMSON1o <166033026+o1crimsor1o@users.noreply.github.com> - 0.11.0-1
- Share the Brahmin family look and add the terminal client and exports.

* Mon Nov 30 2026 o1CRiMSON1o <166033026+o1crimsor1o@users.noreply.github.com> - 0.10.1-1
- Package the desktop and terminal clients together.
