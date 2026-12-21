#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
app_id=io.github.johnpaez.TerminalGPUI
data_dir="${XDG_DATA_HOME:-$HOME/.local/share}"
bin_dir="$HOME/.local/bin"
icons="$data_dir/icons/hicolor"
launcher="$data_dir/applications/$app_id.desktop"

cargo build --release --locked -j 6
stage=$(mktemp -d target/install.XXXXXXXX)
trap 'rm -rf -- "$stage"' EXIT
cat > "$stage/$app_id.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Terminal GPUI
GenericName=Terminal de desarrollo
Comment=Programa con agentes, editor, Git y navegador integrado
Exec="$bin_dir/terminal-gpui"
TryExec=$bin_dir/terminal-gpui
Path=$PWD
Icon=$app_id
StartupWMClass=$app_id
Terminal=false
Categories=Development;IDE;
Keywords=terminal;GPUI;Claude;Codex;HiveCode;OpenCode;Kimi;Git;
DESKTOP
desktop-file-validate "$stage/$app_id.desktop"

for size in 16 24 32 48 64 128 256 512; do
    dimensions="${size}x${size}"
    magick assets/terminal-gpui.png -resize "$dimensions" "$stage/$dimensions.png"
    install -Dm644 "$stage/$dimensions.png" "$icons/$dimensions/apps/$app_id.png"
done

install -d "$bin_dir"
binary=$(mktemp "$bin_dir/.terminal-gpui.XXXXXXXX")
install -m755 target/release/terminal "$binary"
mv -f -- "$binary" "$bin_dir/terminal-gpui"
install -Dm644 "$stage/$app_id.desktop" "$launcher"
gtk-update-icon-cache --force --ignore-theme-index "$icons"
update-desktop-database "$data_dir/applications"
