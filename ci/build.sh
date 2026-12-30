#!/bin/sh
# Builds the release binary of evid for one target and proves that it holds no path of the
# machine that built it:
#
#     ci/build.sh TARGET    ->    target/TARGET/release/evid
#
# CI runs this on every push and the release workflow runs it for every target, so that a
# release is never the first try.
#
# How the paths stay out. Wherever a panic can happen, rustc writes the path of the source
# file into the binary; for a dependency that is a path below the home folder of whoever built
# it. --remap-path-prefix replaces the beginning of such a path. The four folders that belong
# to the machine (home, cargo's home, the toolchain, this checkout) get names that are the same
# on every machine, so two builds of one commit are also the same wherever they are made.
# The proof at the end does not trust the flags: it searches the binary that came out.
set -eu

target=${1:?usage: ci/build.sh TARGET}

fail() {
    echo "ci/build.sh: $*" >&2
    exit 1
}

cd "$(dirname "$0")/.."
here=$(pwd -P)
home=${HOME:?}
cargo_home=${CARGO_HOME:-$home/.cargo}
toolchain=$(rustc --print sysroot)

# Every note and every answer says which build wrote it: the version, and the commit it was made
# from. What is changed and not committed is no build that anybody can make again, and says so.
version=$(sed -n '/^\[package\]$/,/^\[/ s/^version = "\(.*\)"$/\1/p' Cargo.toml)
build=$version+$(git rev-parse --short=12 HEAD)
[ -z "$(git status --porcelain)" ] || build=$build-dirty

# Of two prefixes that fit a path, rustc takes the one given last: the widest comes first.
# The flags are joined by the ASCII unit separator, so that a blank in a path does no harm.
unit=$(printf '\037')
flags=
for remap in "$home=~" "$cargo_home=~/.cargo" "$toolchain=~/.rustup/toolchain" "$here=."; do
    flags="$flags${flags:+$unit}--remap-path-prefix=$remap"
done
# Without -S, two builds of one commit in two folders differ in the UUID of the binary and in
# nothing else (tried). Apple's linker makes the UUID from all it is about to write, and that
# includes a list of the object files with their folders, which is stripped only afterwards.
# -S keeps the list from being made.
case $target in
*-apple-darwin) flags="$flags$unit-Clink-arg=-Wl,-S" ;;
esac
EVID_BUILD=$build CARGO_ENCODED_RUSTFLAGS=$flags cargo build --release --locked --target "$target"
bin=${CARGO_TARGET_DIR:-target}/$target/release/evid

# A search that cannot find anything proves nothing by finding nothing. So first: what the
# binary says of itself has to be found in it, by the same search.
says=$("$bin" --version)
[ "$says" = "evid $build" ] || fail "it calls itself '$says', and is evid $build"
grep -a -q -F -e "$build" "$bin" ||
    fail "the search does not find '$build' in $bin: it proves nothing"

for path in "$here" "$home" "$cargo_home" "$toolchain" /Users/ /home/; do
    if grep -a -q -F -e "$path" "$bin"; then
        strings -a "$bin" | grep -F -e "$path" | head -5 >&2 || true
        fail "$bin holds a path of this machine: $path"
    fi
done

# The Linux binaries are to run on any Linux: nothing in them may be left to the machine.
case $target in
*-linux-musl)
    kind=$(file "$bin")
    case $kind in
    *"statically linked"* | *"static-pie linked"*) ;;
    *) fail "$bin is not statically linked: $kind" ;;
    esac
    ;;
esac

echo "ci/build.sh: $says for $target, no path of this machine in it"
shasum -a 256 "$bin"
