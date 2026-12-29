#!/bin/sh
# Packs the release binary that ci/build.sh made, with the licence, and writes the SHA-256 of
# the archive beside it:
#
#     ci/pack.sh TARGET NAME    ->    target/dist/NAME.tar.gz and NAME.tar.gz.sha256
#
# The archive of one commit is the same bytes whenever and wherever it is made: the files in a
# fixed order, with the time of the commit, with no owner, and with no time or name in the
# gzip header. That takes GNU tar, which is `tar` on Linux and `gtar` on macOS.
set -eu

usage="usage: ci/pack.sh TARGET NAME"
target=${1:?$usage}
name=${2:?$usage}

fail() {
    echo "ci/pack.sh: $*" >&2
    exit 1
}

case $name in
*/* | .*) fail "'$name' is no name for an archive: it may hold no / and begin with no dot" ;;
esac

cd "$(dirname "$0")/.."
tar=tar
tar --version | grep -q 'GNU tar' || tar=gtar
command -v "$tar" >/dev/null || fail "GNU tar is needed, and this machine has none as tar or gtar"

out=${CARGO_TARGET_DIR:-target}
dist=$out/dist
when=${SOURCE_DATE_EPOCH:-$(git log -1 --format=%ct)}

mkdir -p "$dist/$name"
cp "$out/$target/release/evid" LICENSE "$dist/$name/"
chmod 755 "$dist/$name/evid"
chmod 644 "$dist/$name/LICENSE"

"$tar" --create --file="$dist/$name.tar" --directory="$dist" --format=ustar \
    --mtime="@$when" --owner=0 --group=0 --numeric-owner \
    "$name/LICENSE" "$name/evid"
gzip -9 --no-name --force "$dist/$name.tar"
(cd "$dist" && shasum -a 256 "$name.tar.gz" >"$name.tar.gz.sha256")

echo "ci/pack.sh: $dist/$name.tar.gz"
cat "$dist/$name.tar.gz.sha256"
