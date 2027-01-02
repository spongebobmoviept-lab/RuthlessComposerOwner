# Build it yourself

You need [Rust](https://rustup.rs) (a current stable version), a C and C++ compiler, and CMake.

| System | What else |
|---|---|
| Windows | Visual Studio Build Tools with "Desktop development with C++", and [NASM](https://www.nasm.us) |
| Mac | `xcode-select --install`, and `brew install cmake` |
| Linux (Ubuntu, Debian) | `sudo apt install build-essential cmake pkg-config clang libclang-dev libssl-dev libdbus-1-dev libudev-dev libasound2-dev` |

```
git clone https://github.com/spongebobmoviept-lab/RuthlessComposer
cd RuthlessComposer/app
cargo run --release -p composer
```

The first build takes a while, because it builds every library too.

## Tests

Three parts, each with its own tests. They need no controller and no internet.

```
cargo test --workspace            # in the main folder: what the program knows about a system
cd net && cargo test --workspace  # the network part
cd app && cargo test --workspace  # the window
```

## Before a release

The made-up house in `crates/areas/c4-area-plan/tests/round_trip.rs` runs with every test run. Real projects are bigger and
odder, so a release also needs this one, on a folder with real saved projects (they are only read, and never part of this
repository):

```
C4_REAL_PROJECTS=/folder/with/projects cargo test -p c4-area-plan --test round_trip -- --ignored --nocapture
```

Every project is written back into a copy of itself and has to come back line for line. It is also written by name into the same
house without scripts, and then the answer has to name exactly the steps that are missing.

The rule for every test of something that writes a file or changes a system: compare the result with the **original**, read
by other code than the code under test. What a tool says about its own work is not a proof. And put the bug back once: a test
that does not fail then tests nothing.

An online service being unreachable is not a fault in the project: when Control4's update service, OvrC, a camera or the
internet cannot be reached, the program must stay calm and keep working, and must **not** raise the error count on the
screen. Every reader of such a service has a test that runs it against a dead address and checks the result is a quiet
"couldn't reach it right now", logged as a warning, not an error. Mike, 2027-01-01: silent error spam from a blocked
update check is not acceptable. The codes that count as "couldn't reach it" stand in one place, `AreaError::only_reach`
(`crates/c4-ctx/src/error.rs`): both logs go by it, and a page does not ask such a service again by itself for ten minutes.

Open every download before it is published and look which version is inside: a file name proves nothing.

## Packages

`app/package/README.md` says how the downloads are made. A copy that you build and start directly has no launcher, so it cannot update itself.
