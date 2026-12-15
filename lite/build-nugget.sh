#!/bin/sh
# Builds ost-cli lite for Nugget Linux (Macintosh Plus: 68000, no MMU,
# uClinux) with Nugget's own toolchain, into dist/nugget/ost-cli.
#
# Needs Docker and the toolchain from a Nugget Linux checkout
# (https://github.com/ActionRetro/nugget-linux, "Building", step 1, then
# docker/build-uclibc.sh): the macplus-build image and the macplus-xtools
# and macplus-work volumes.
#
# The flags are the ones Nugget builds its own commands with (its
# userland/build-userland.sh): a bFLT binary, data through %a5
# (-msep-data) so the code runs in place, and the small C library without
# threads (sysroot-bb).
set -eu
cd "$(dirname "$0")/.."
VERSION=${VERSION:-$(git describe --tags --always --dirty 2>/dev/null | sed 's/^v//' || echo dev)}
mkdir -p dist/nugget
docker run --rm \
	-v macplus-xtools:/home/build/x-tools -v macplus-work:/home/build/work \
	-v "$PWD/lite:/lite:ro" -v "$PWD/dist/nugget:/out" \
	-e VERSION="$VERSION" macplus-build bash -euc '
CROSS=m68k-macplus-uclinux-uclibc-
FLTHDR=$(ls /home/build/x-tools/*/bin/*flthdr | head -1)
# libgcc divide and multiply call each other with 16-bit branches: link
# them all at once (as Nugget does).
${CROSS}gcc --sysroot=/home/build/work/sysroot-bb -Os -m68000 -msep-data -fno-common \
  -ffunction-sections -fdata-sections -Wl,--gc-sections -Wl,-elf2flt -Wl,-move-rodata \
  -Wl,-u,__mulsi3,-u,__divsi3,-u,__udivsi3,-u,__modsi3,-u,__umodsi3 \
  -std=gnu99 -Wall -Wextra \
  -DOST_VERSION="\"$VERSION\"" -DOST_BUF=8192 -DOST_CONNECTIONS=1 \
  -o /tmp/ost-cli /lite/ost-lite.c
# Stack: 8 KB (the resolver keeps buffers on it).
$FLTHDR -s 8192 /tmp/ost-cli >/dev/null
$FLTHDR /tmp/ost-cli | sed -n "/Data Start/p;/BSS End/p;/Stack Size/p"
per=$($FLTHDR /tmp/ost-cli | awk "/Data Start/{ds=strtonum(\$3)} /BSS End/{be=strtonum(\$3)} /Stack Size/{st=strtonum(\$3)} END{print be-ds+st}")
echo "per-process RAM: $per bytes (data + bss + stack; under 32 KB fits a 32 KB block)"
cp /tmp/ost-cli /out/ost-cli
'
ls -l dist/nugget/ost-cli
file dist/nugget/ost-cli 2>/dev/null || true
