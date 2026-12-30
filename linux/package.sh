#!/bin/sh
# Build the Linux release files from target/release.
# Keep this file LF-only so Linux can execute it.
set -eu
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1 | tr -d '\r')
out="$root/dist"
stage="$out/horsepower-linux-amd64"
rm -rf "$out"
mkdir -p "$stage" "$out/deb/DEBIAN" "$out/deb/usr/bin" \
  "$out/deb/usr/share/applications" "$out/deb/usr/share/icons/hicolor/256x256/apps" \
  "$out/rpm/usr/bin" "$out/rpm/usr/share/applications" \
  "$out/rpm/usr/share/icons/hicolor/256x256/apps"

install -m 755 "$root/target/release/horsepower" "$stage/horsepower"
install -m 755 "$root/target/release/hp-control" "$stage/hp-control"
install -m 644 "$root/linux/horsepower.desktop" "$stage/horsepower.desktop"
install -m 644 "$root/assets/horsepower.png" "$stage/horsepower.png"
install -m 644 "$root/README.md" "$stage/README.md"
tar -C "$out" -czf "$out/horsepower-linux-amd64.tar.gz" horsepower-linux-amd64

install -m 755 "$root/target/release/horsepower" "$out/deb/usr/bin/horsepower"
install -m 755 "$root/target/release/hp-control" "$out/deb/usr/bin/hp-control"
install -m 644 "$root/linux/horsepower.desktop" "$out/deb/usr/share/applications/horsepower.desktop"
install -m 644 "$root/assets/horsepower.png" "$out/deb/usr/share/icons/hicolor/256x256/apps/horsepower.png"
cat > "$out/deb/DEBIAN/control" <<EOF
Package: horsepower
Version: $version
Section: utils
Priority: optional
Architecture: amd64
Depends: libx11-6, libxkbcommon-x11-0, pkexec
Maintainer: HorsePower
Description: HP performance profiles and laptop controls
 Early Linux build. Tested only in a virtual machine, not on a native HP PC.
EOF
dpkg-deb --build "$out/deb" "$out/horsepower_amd64.deb"

if command -v rpmbuild >/dev/null 2>&1; then
  rpmroot="$out/rpmbuild"
  mkdir -p "$rpmroot/BUILD" "$rpmroot/RPMS" "$rpmroot/SOURCES" "$rpmroot/SPECS" "$rpmroot/SRPMS"
  cat > "$rpmroot/SPECS/horsepower.spec" <<EOF
Name: horsepower
Version: $version
Release: 1
Summary: HP performance profiles and laptop controls
License: MIT
BuildArch: x86_64
Requires: libX11, libxkbcommon-x11, polkit
%description
Early Linux build. Tested only in a virtual machine, not on a native HP PC.
%install
mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/share/applications %{buildroot}/usr/share/icons/hicolor/256x256/apps
install -m 755 $root/target/release/horsepower %{buildroot}/usr/bin/horsepower
install -m 755 $root/target/release/hp-control %{buildroot}/usr/bin/hp-control
install -m 644 $root/linux/horsepower.desktop %{buildroot}/usr/share/applications/horsepower.desktop
install -m 644 $root/assets/horsepower.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/horsepower.png
%files
/usr/bin/horsepower
/usr/bin/hp-control
/usr/share/applications/horsepower.desktop
/usr/share/icons/hicolor/256x256/apps/horsepower.png
EOF
  rpmbuild --define "_topdir $rpmroot" -bb "$rpmroot/SPECS/horsepower.spec"
  cp "$rpmroot/RPMS/x86_64/"horsepower-"$version"-1*.rpm "$out/horsepower-linux.x86_64.rpm"
fi

echo "Wrote packages in $out"
ls -l "$out"
