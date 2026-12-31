#!/bin/bash
# Runs ON the Mac (bash 3.2). Its copy there is ~/composer/mac-live.sh, put there by "mac.sh tools".
#   mac-live.sh build   builds whenever a new version arrived from Mike's PC ("mac.sh follow" sends one each
#                       time it builds there) and puts the program at ~/composer/live/now/composer
#   mac-live.sh once    one such build now
#   mac-live.sh show    the program on the Mac's own screen; it starts itself again as each new version
# What happened: ~/composer/live/builder.log (one line per build). The Mac never scans its network: it is
# the rental company's. No certificate and no sign-in of Mike's is on this Mac.
. "$HOME/.cargo/env"
top="$HOME/composer/native"; out="$HOME/composer/live"; now="$out/now"; mkdir -p "$now"
export CARGO_TARGET_DIR="$HOME/composer/build/app" CARGO_TERM_COLOR=never
make() {
  if nice -n 10 cargo build --manifest-path "$top/app/Cargo.toml" -p composer -p ui-shell > "$out/build.log" 2>&1; then
    for b in composer composer-mcp; do
      if [ -x "$CARGO_TARGET_DIR/debug/$b" ] && ! cmp -s "$CARGO_TARGET_DIR/debug/$b" "$now/$b"; then
        cp "$CARGO_TARGET_DIR/debug/$b" "$now/$b.new" && mv "$now/$b.new" "$now/$b"
      fi
    done
    echo "$(date +%T) built the version that built on the PC at $(date -r "${1:-0}" +%H:%M:%S)" >> "$out/builder.log"
  else
    echo "$(date +%T) does not build here: $(grep -m1 '^error' "$out/build.log" | cut -c1-160)" >> "$out/builder.log"
    return 1
  fi
}
case "${1:-build}" in
  once) make "$(cat "$top/.mac-synced" 2>/dev/null)" ;;
  build)
    last=
    while :; do
      n=$(cat "$top/.mac-synced" 2>/dev/null)
      if [ -n "$n" ] && [ "$n" != "$last" ]; then last=$n; make "$n"; fi
      sleep 3
    done ;;
  show)
    shift
    exec env COMPOSER_LIVE="$now/composer" "$now/composer" --size 1500x940 "$@" ;;
  *) sed -n 2,8p "$0" ;;
esac
