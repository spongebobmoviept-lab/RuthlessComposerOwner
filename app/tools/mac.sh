#!/bin/bash
# mac.sh: build and test the program on the Mac (Apple silicon) that Mike rented on Dec 24, 2026.
# The source of truth stays on this PC. Only what the build needs is copied: the three workspaces.
# Never copied: build folders, the dealer certificate, kept sign-ins, customers' files, notes.
#   mac.sh sync                 copy the source as it is this moment (may hold a half-written line of somebody)
#   mac.sh built                copy the source of the last version that built on this PC
#   mac.sh follow               keep doing that, for as long as it runs
#   mac.sh run <command...>     run a command there, in ~/composer/native, with cargo on the PATH
#   mac.sh build [app|crates|net]   build one workspace there (default: app, the program itself)
#   mac.sh test  [app|crates|net] [cargo test arguments]
#   mac.sh get <file on the Mac> <folder here>   fetch a file (a picture, a log)
#   mac.sh seed                 (with WORK=<name>) start your build folders as a copy of the live ones: no long first build
# WORK=<name> before sync, run, build, test: a tree and build folders of your own on the Mac.
# The Mac is reached as "rentamac" (~/.ssh/config). On the Mac NOTHING scans the network: it is the
# rental company's network, not ours.
set -u
HERE="$(cd "$(dirname "$0")/../.." && pwd)"
MAC=rentamac
# WORK=<name>: a tree and build folders of your own on the Mac (~/composer/work/<name>), so that your copy and
# the live one (which only ever gets versions that built on the PC) do not overwrite each other.
W="${WORK:-}"
if [ -n "$W" ]; then THERE="~/composer/work/$W/native"; B="\$HOME/composer/build/$W-"; else THERE='~/composer/native'; B='$HOME/composer/build/'; fi
ENVS='. ~/.cargo/env; export CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0;'
case "${1:-}" in
  sync)
    # tar through ssh: this PC's rsync and the Mac's own rsync do not get along (it hangs).
    # Files keep their times, so the Mac only builds again what changed. What is gone here is removed there.
    cd "$HERE" || exit 1
    find Cargo.toml Cargo.lock rustfmt.toml crates app net \( -name target -o -name 'target-*' -o -name __pycache__ \) -prune -o -type f ! -name '*.pyc' ! -name '*.orig' ! -name .DS_Store -print | LC_ALL=C sort > /tmp/claude-1000/mac-manifest.$$ || exit 1
    cp /tmp/claude-1000/mac-manifest.$$ "$HERE/.mac-manifest"
    tar czf - --no-recursion -T /tmp/claude-1000/mac-manifest.$$ .mac-manifest | ssh -o BatchMode=yes $MAC "mkdir -p $THERE && cd $THERE && tar xzf - && find Cargo.toml Cargo.lock rustfmt.toml crates app net -type f 2>/dev/null | LC_ALL=C sort > .mac-have && LC_ALL=C comm -23 .mac-have .mac-manifest > .mac-gone; n=0; while IFS= read -r f; do rm -f -- \"\$f\"; n=\$((n+1)); done < .mac-gone; echo \"copied \$(wc -l < .mac-manifest | tr -d ' ') files, removed \$n that are gone\""
    r=$?; rm -f /tmp/claude-1000/mac-manifest.$$ "$HERE/.mac-manifest"; exit $r ;;
  built)
    # The source of the last version that BUILT on this PC (live.sh keeps it), and nothing newer.
    f="$HERE/target-live/now/source.tgz"; [ -s "$f" ] || { echo "no built version kept yet"; exit 1; }
    stamp=$(stat -c %Y "$f")
    ssh -o BatchMode=yes $MAC "mkdir -p $THERE && cat > ~/composer/source.tgz && cd $THERE && tar tzf ~/composer/source.tgz | LC_ALL=C sort > .mac-manifest && tar xzf ~/composer/source.tgz && find Cargo.toml Cargo.lock rustfmt.toml crates app net -type f 2>/dev/null | LC_ALL=C sort > .mac-have && LC_ALL=C comm -23 .mac-have .mac-manifest > .mac-gone; n=0; while IFS= read -r g; do rm -f -- \"\$g\"; n=\$((n+1)); done < .mac-gone; echo $stamp > .mac-synced; echo \"the version that built here at \$(date -r $stamp +%H:%M:%S) is on the Mac: \$(wc -l < .mac-manifest | tr -d ' ') files, \$n removed\"" < "$f" ;;
  follow)
    # Runs on this PC for as long as the Mac is rented: every version that builds here goes to the Mac.
    last=
    while :; do
      f="$HERE/target-live/now/source.tgz"; n=$(stat -c %Y "$f" 2>/dev/null)
      if [ -n "$n" ] && [ "$n" != "$last" ]; then "$0" built && last=$n; fi
      sleep 5
    done ;;
  seed)
    [ -n "$W" ] || { echo "seed is for a tree of your own: WORK=<name> mac.sh seed"; exit 1; }
    ssh -o BatchMode=yes $MAC "mkdir -p ~/composer/work/$W && for w in app crates net; do [ -d ~/composer/build/$w ] && [ ! -d ~/composer/build/$W-\$w ] && cp -Rc ~/composer/build/\$w ~/composer/build/$W-\$w; done; ls -d ~/composer/build/$W-* 2>/dev/null | tr '\n' ' '" ;;
  tools)
    # The script that runs on the Mac itself (builder and window): outside the copied tree, so no copy removes it.
    scp -q -o BatchMode=yes "$HERE/app/tools/mac-live.sh" $MAC:composer/mac-live.sh && ssh -o BatchMode=yes $MAC 'chmod +x ~/composer/mac-live.sh && echo "mac-live.sh is on the Mac"' ;;
  run)
    shift; ssh -o BatchMode=yes $MAC "$ENVS cd $THERE && $*" ;;
  build)
    w="${2:-app}"; d="$w"; [ "$w" = crates ] && d=.
    ssh -o BatchMode=yes $MAC "$ENVS cd $THERE/$d && CARGO_TARGET_DIR=${B}$w cargo build ${ARGS:-} 2>&1 | tail -${TAIL:-40}" ;;
  test)
    w="${2:-app}"; d="$w"; [ "$w" = crates ] && d=.; shift; shift 2>/dev/null
    ssh -o BatchMode=yes $MAC "$ENVS cd $THERE/$d && CARGO_TARGET_DIR=${B}$w cargo test $* 2>&1 | tail -${TAIL:-60}" ;;
  get)
    scp -q -o BatchMode=yes "$MAC:$2" "$3" ;;
  *) sed -n 2,16p "$0" ;;
esac
