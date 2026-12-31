#!/usr/bin/env bash
# Shared by the package scripts: builds the program and lays out what is packed.
#   build.sh <folder>     Linux and macOS
# FEATURES="ui-system,field" builds only those parts (default: everything).
# COMPOSER_GITHUB_CLIENT_ID=... puts the GitHub registration in (it is public, not a secret).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd); app=$(dirname "$here"); native=$(dirname "$app")
out=${1:?build.sh <folder>}
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' "$app/Cargo.toml")
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "the version in app/Cargo.toml has to be three numbers" >&2; exit 1; }
target=${CARGO_TARGET_DIR:-$native/target-field}/package
jobs=${JOBS:-3}
exe=""
# No folder of this computer ends up in the program. Function names stay, for crash reports.
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$app=app --remap-path-prefix=$native=native --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo --remap-path-prefix=$HOME=home"
export CARGO_PROFILE_RELEASE_STRIP=${STRIP:-debuginfo}
features=(); [ -n "${FEATURES:-}" ] && features=(--no-default-features --features "$FEATURES")
[ "${OWNER:-}" = 1 ] && features+=(--features owner)  # owner build: default features plus owner mode
link=()
if [ "$(uname -s)" = Linux ]; then
  # glibc 2.43 has a new version of this one function; without this the program would not start on
  # Debian 13 or Ubuntu 24.04. The old version is in every glibc.
  case $(uname -m) in x86_64) old=GLIBC_2.2.5;; *) old=GLIBC_2.17;; esac
  mkdir -p "$target"
  printf 'float old_atan2f(float, float);\n__asm__(".symver old_atan2f,atan2f@%s");\nfloat __wrap_atan2f(float y, float x) { return old_atan2f(y, x); }\n' "$old" > "$target/old-libm.c"
  cc -O2 -fPIC -c "$target/old-libm.c" -o "$target/old-libm.o"
  link=(-C "link-arg=$target/old-libm.o" -C link-arg=-Wl,--wrap=atan2f)
fi
CARGO_TARGET_DIR=$target cargo rustc --release --locked -j "$jobs" --manifest-path "$app/Cargo.toml" -p composer --bin composer ${features[@]+"${features[@]}"} -- ${link[@]+"${link[@]}"} >&2
CARGO_TARGET_DIR=$target/launcher cargo build --release -j "$jobs" --manifest-path "$here/launcher/Cargo.toml" >&2
rm -rf "$out"; mkdir -p "$out/app"
cp "$target/release/composer$exe" "$out/app/composer-app$exe"
cp "$target/launcher/release/composer-launcher$exe" "$out/composer$exe"
printf '%s\n' "$version" > "$out/app/VERSION"
cat > "$out/README.txt" <<T
Composer $version

Start "composer". Everything it needs is in this folder; nothing has to be installed.
Settings: ~/.config/c4composer   Log and reports: ~/.local/state/c4composer
Updates: ~/.local/share/c4composer/app
T
echo "$version"
