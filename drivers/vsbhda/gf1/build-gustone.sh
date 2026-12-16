#!/bin/sh
set -eu
target=$1
mkdir -p "$target"
up=fd83a642b269bc105ef3814d40715d62dcf2f460
git init -q "$target/upstream"
git -C "$target/upstream" fetch -q --depth=1 https://github.com/ecliptik/doskutsu "$up"
test "$(git -C "$target/upstream" rev-parse FETCH_HEAD)" = "$up"
src=.sdl-dos-ports/shared/tests/probes/gustone.c
git -C "$target/upstream" show "FETCH_HEAD:$src" > "$target/gustone.c"
curl --disable --proto '=https' --proto-redir '=https' -fLsS --retry 3 --max-time 120 \
  https://github.com/andrewwutw/build-djgpp/releases/download/v3.4/djgpp-linux64-gcc1220.tar.bz2 -o "$target/djgpp.tar.bz2"
echo "8464f17017d6ab1b2bb2df4ed82357b5bf692e6e2b7fee37e315638f3d505f00  $target/djgpp.tar.bz2" | sha256sum -c -
tar -xjf "$target/djgpp.tar.bz2" -C "$target"
export PATH="$target/djgpp/bin:$PATH"
# Upstream gustone compile flags; compile the original file only, no shim.
i586-pc-msdosdjgpp-gcc -march=i486 -mtune=pentium -O2 -Wall -o "$target/GUSTONE.EXE" "$target/gustone.c" -lm
sha256sum "$target/gustone.c" "$target/GUSTONE.EXE"
