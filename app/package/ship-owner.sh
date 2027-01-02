#!/usr/bin/env bash
# Owner-mode release packages, built the same way ship.sh builds the dealer ones, but with the
# `owner` feature (default features + owner). Nothing is uploaded, published or installed.
#   ship-owner.sh [linux] [windows] [mac]      default: linux windows mac
# OUT=<folder> (default: <build folder>/ship-owner). Standard asset names so the in-app updater finds them.
set -u
here=$(cd "$(dirname "$0")" && pwd); app=$(dirname "$here"); native=$(dirname "$app"); repo=$(dirname "$native")
B=${BUILDS:-/mnt/macvm/composer-build}; out=${OUT:-$B/ship-owner}; mkdir -p "$out"
version=$(sed -n '/\[workspace.package\]/,/^$/s/^version = "\(.*\)"/\1/p' "$app/Cargo.toml"); name=composer-$version
chain=$(rustc --print sysroot)

linux() {
  mkdir -p "$B/target-old-owner"
  podman run --rm -v "$repo:$repo:ro" -v "$B/target-old-owner:/t" -v "$HOME/.cargo:$HOME/.cargo" -v "$chain:$chain:ro" \
    -e HOME="$HOME" -e PATH="$chain/bin:/usr/bin:/bin:/usr/sbin:/sbin" -e CARGO_TARGET_DIR=/t -e JOBS=8 -e OWNER=1 \
    -w "$app" composer-old-linux bash package/linux/package.sh /t/dist || return 1
  # Of this version by name, and looked into: packages of earlier versions lie in the same folder (0.2.42 went out with 0.2.41 inside).
  local deb=$B/target-old-owner/dist/c4composer_${version}_amd64.deb
  [ "$(dpkg-deb -f "$deb" Version)" = "$version" ] || { echo "$deb is not version $version" >&2; return 1; }
  rm -rf "$out/linux"; mkdir -p "$out/linux"
  cp "$B/target-old-owner/dist/$name-linux-x86_64.tar.gz" "$out/linux/" || return 1
  cp "$deb" "$out/linux/$name-linux-x86_64.deb" || return 1
  (cd "$out/linux" && sha256sum "$name-linux-x86_64.tar.gz" "$name-linux-x86_64.deb" > SHA256SUMS)
}

windows() {
  export AWS_LC_SYS_PREBUILT_NASM=1 CXXSTDLIB_x86_64_pc_windows_gnu=static=stdc++
  local t=x86_64-pc-windows-gnu r=x86_64-pc-windows-gnu/release w="$out/windows" d cxx leak
  d="$w/$name"; cxx=$(dirname "$(x86_64-w64-mingw32-g++ -print-file-name=libstdc++.a)")
  export RUSTFLAGS="-L native=$cxx -C link-arg=-lbcrypt -C target-feature=+crt-static --remap-path-prefix=$B/target-win-owner=target --remap-path-prefix=$app=app --remap-path-prefix=$native=native --remap-path-prefix=$HOME/.cargo=cargo --remap-path-prefix=$HOME=home"
  export CARGO_PROFILE_RELEASE_STRIP=debuginfo CARGO_INCREMENTAL=0
  nice cargo build -j8 --release --locked --features owner --target $t --manifest-path "$app/Cargo.toml" -p composer --bin composer --target-dir "$B/target-win-owner" || return 1
  nice cargo build --release --target $t --manifest-path "$here/launcher/Cargo.toml" --target-dir "$B/target-win-owner-launcher" || return 1
  leak=$( { strings -n6 "$B/target-win-owner/$r/composer.exe"; strings -n6 "$B/target-win-owner-launcher/$r/composer-launcher.exe"; } | grep -aE "/home/mike|/mnt/macvm|/home/[^/]+/\.cargo" || true )
  [ -z "$leak" ] || { echo "LEAK, not packaging: $leak" >&2; return 1; }
  rm -rf "$w"; mkdir -p "$d/app"
  cp "$B/target-win-owner/$r/composer.exe" "$d/app/composer-app.exe"
  cp "$B/target-win-owner-launcher/$r/composer-launcher.exe" "$d/composer.exe"
  printf '%s\n' "$version" > "$d/app/VERSION"
  printf 'Composer %s (owner mode)\r\n\r\nStart "composer". Everything it needs is in this folder; nothing has to be installed.\r\nSettings: %%APPDATA%%\\c4composer\r\n' "$version" > "$d/README.txt"
  (cd "$w" && tar --owner=0 --group=0 -czf "$name-windows-x86_64.tar.gz" "$name" && zip -qr "$name-windows-x86_64.zip" "$name" && sha256sum ./*.tar.gz ./*.zip | sed 's# \./# #' > SHA256SUMS && rm -rf "$name")
}

mac() {
  WORK=owner "$app/tools/mac.sh" sync || return 1
  WORK=owner "$app/tools/mac.sh" run "cd app && CARGO_TARGET_DIR=\$HOME/composer/build/owner-release JOBS=8 OWNER=1 bash package/macos/package.sh \$HOME/composer/owner-dist" || return 1
  rm -rf "$out/mac"; mkdir -p "$out/mac"
  for f in "$name-macos-aarch64.dmg" "$name-macos-aarch64.tar.gz" SHA256SUMS; do
    WORK=owner "$app/tools/mac.sh" get "composer/owner-dist/$f" "$out/mac/" || return 1
  done
  (cd "$out/mac" && sha256sum -c SHA256SUMS)
}

[ $# -gt 0 ] || set -- linux windows mac
for p in "$@"; do ( $p > "$out/$p.log" 2>&1; echo "$p exit $?" >> "$out/$p.log"; echo "=== $p: $(tail -n1 "$out/$p.log")" ) & done; wait
echo "ship-owner done; assets under $out/"