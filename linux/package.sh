#!/bin/sh
# Build the Linux release files from target/release.
# Keep this file LF-only so Linux can execute it.
set -eu
for tool in dpkg-deb rpmbuild zstd; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    printf 'Linux packaging requires %s. Install it before running %s.\n' "$tool" "$0" >&2
    exit 1
  fi
done
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -n 1 | tr -d '\r')
out="$root/dist"
stage="$out/horsepower-linux-amd64"
mkdir -p "$out"
# Replace only Linux packaging outputs. Keep Windows artifacts such as HorsePowerSetup.exe.
rm -rf "$stage" "$out/deb" "$out/rpm" "$out/rpmbuild" "$out/arch"
rm -f \
  "$out/horsepower-linux-amd64.tar.gz" \
  "$out/horsepower_amd64.deb" \
  "$out/horsepower-linux.x86_64.rpm" \
  "$out/horsepower-linux.pkg.tar.zst"
mkdir -p "$stage" "$out/deb/DEBIAN" "$out/deb/usr/bin" \
  "$out/deb/usr/share/applications" "$out/deb/usr/share/icons/hicolor/256x256/apps" \
  "$out/rpm/usr/bin" "$out/rpm/usr/share/applications" \
  "$out/rpm/usr/share/icons/hicolor/256x256/apps"

install -m 755 "$root/target/release/horsepower" "$stage/horsepower"
install -m 755 "$root/target/release/hp-control" "$stage/hp-control"
install -m 755 "$root/linux/horsepower-write" "$stage/horsepower-write"
install -m 755 "$root/linux/cachy-check.sh" "$stage/cachy-check.sh"
install -m 644 "$root/linux/horsepower.desktop" "$stage/horsepower.desktop"
install -m 644 "$root/linux/org.horsepower.write.policy" "$stage/org.horsepower.write.policy"
install -m 644 "$root/assets/horsepower.png" "$stage/horsepower.png"
install -m 644 "$root/README.md" "$stage/README.md"
install -m 644 "$root/LICENSE" "$stage/LICENSE"
install -m 644 "$root/THIRD-PARTY-LICENSES.txt" "$stage/THIRD-PARTY-LICENSES.txt"
install -m 644 "$root/linux/90-horsepower-backlight.rules" "$stage/90-horsepower-backlight.rules"
tar -C "$out" -czf "$out/horsepower-linux-amd64.tar.gz" horsepower-linux-amd64

install -m 755 "$root/target/release/horsepower" "$out/deb/usr/bin/horsepower"
install -m 755 "$root/target/release/hp-control" "$out/deb/usr/bin/hp-control"
install -d "$out/deb/usr/lib/horsepower" "$out/deb/usr/share/polkit-1/actions"
install -m 755 "$root/linux/horsepower-write" "$out/deb/usr/lib/horsepower/horsepower-write"
install -m 644 "$root/linux/org.horsepower.write.policy" "$out/deb/usr/share/polkit-1/actions/org.horsepower.write.policy"
install -m 644 "$root/linux/horsepower.desktop" "$out/deb/usr/share/applications/horsepower.desktop"
install -m 644 "$root/assets/horsepower.png" "$out/deb/usr/share/icons/hicolor/256x256/apps/horsepower.png"
install -d "$out/deb/usr/share/doc/horsepower"
install -m 644 "$root/LICENSE" "$out/deb/usr/share/doc/horsepower/LICENSE"
install -m 644 "$root/THIRD-PARTY-LICENSES.txt" "$out/deb/usr/share/doc/horsepower/THIRD-PARTY-LICENSES.txt"
install -d "$out/deb/usr/lib/udev/rules.d"
install -m 644 "$root/linux/90-horsepower-backlight.rules" "$out/deb/usr/lib/udev/rules.d/90-horsepower-backlight.rules"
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
dpkg-deb --root-owner-group --build "$out/deb" "$out/horsepower_amd64.deb"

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
mkdir -p %{buildroot}/usr/bin %{buildroot}/usr/lib/horsepower %{buildroot}/usr/share/applications %{buildroot}/usr/share/icons/hicolor/256x256/apps %{buildroot}/usr/share/polkit-1/actions %{buildroot}/usr/share/doc/horsepower
install -m 755 $root/target/release/horsepower %{buildroot}/usr/bin/horsepower
install -m 755 $root/target/release/hp-control %{buildroot}/usr/bin/hp-control
install -m 755 $root/linux/horsepower-write %{buildroot}/usr/lib/horsepower/horsepower-write
install -m 644 $root/linux/org.horsepower.write.policy %{buildroot}/usr/share/polkit-1/actions/org.horsepower.write.policy
install -m 644 $root/linux/horsepower.desktop %{buildroot}/usr/share/applications/horsepower.desktop
install -m 644 $root/assets/horsepower.png %{buildroot}/usr/share/icons/hicolor/256x256/apps/horsepower.png
install -m 644 $root/LICENSE %{buildroot}/usr/share/doc/horsepower/LICENSE
install -m 644 $root/THIRD-PARTY-LICENSES.txt %{buildroot}/usr/share/doc/horsepower/THIRD-PARTY-LICENSES.txt
mkdir -p %{buildroot}/usr/lib/udev/rules.d
install -m 644 $root/linux/90-horsepower-backlight.rules %{buildroot}/usr/lib/udev/rules.d/90-horsepower-backlight.rules
%files
%defattr(-,root,root,-)
/usr/bin/horsepower
/usr/bin/hp-control
/usr/lib/horsepower/horsepower-write
/usr/share/polkit-1/actions/org.horsepower.write.policy
/usr/share/applications/horsepower.desktop
/usr/share/icons/hicolor/256x256/apps/horsepower.png
/usr/share/doc/horsepower/LICENSE
/usr/share/doc/horsepower/THIRD-PARTY-LICENSES.txt
/usr/lib/udev/rules.d/90-horsepower-backlight.rules
EOF
rpmbuild --define "_topdir $rpmroot" -bb "$rpmroot/SPECS/horsepower.spec"
cp "$rpmroot/RPMS/x86_64/"horsepower-"$version"-1*.rpm "$out/horsepower-linux.x86_64.rpm"

arch="$out/arch"
mkdir -p "$arch/usr/bin" "$arch/usr/lib/horsepower" "$arch/usr/share/applications" \
  "$arch/usr/share/icons/hicolor/256x256/apps" "$arch/usr/share/polkit-1/actions" \
  "$arch/usr/share/doc/horsepower" "$arch/usr/lib/udev/rules.d"
install -m 755 "$root/target/release/horsepower" "$arch/usr/bin/horsepower"
install -m 755 "$root/target/release/hp-control" "$arch/usr/bin/hp-control"
install -m 755 "$root/linux/horsepower-write" "$arch/usr/lib/horsepower/horsepower-write"
install -m 644 "$root/linux/org.horsepower.write.policy" "$arch/usr/share/polkit-1/actions/org.horsepower.write.policy"
install -m 644 "$root/linux/horsepower.desktop" "$arch/usr/share/applications/horsepower.desktop"
install -m 644 "$root/assets/horsepower.png" "$arch/usr/share/icons/hicolor/256x256/apps/horsepower.png"
install -m 644 "$root/LICENSE" "$arch/usr/share/doc/horsepower/LICENSE"
install -m 644 "$root/THIRD-PARTY-LICENSES.txt" "$arch/usr/share/doc/horsepower/THIRD-PARTY-LICENSES.txt"
install -m 644 "$root/linux/90-horsepower-backlight.rules" "$arch/usr/lib/udev/rules.d/90-horsepower-backlight.rules"
size=$(du -sb "$arch" | cut -f1)
cat > "$arch/.PKGINFO" <<EOF
pkgname = horsepower
pkgver = $version-1
pkgdesc = HP performance profiles and laptop controls
url = https://github.com/cedarRed123/horsepower
builddate = $(date +%s)
packager = HorsePower
size = $size
arch = x86_64
license = MIT
depend = libx11
depend = libxkbcommon-x11
depend = polkit
EOF
tar -C "$arch" --owner=0 --group=0 --zstd -cf "$out/horsepower-linux.pkg.tar.zst" .PKGINFO usr

echo "Wrote packages in $out"
ls -l "$out"
