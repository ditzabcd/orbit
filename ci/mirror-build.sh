#!/bin/sh
set -eu

# Build a portable, video-first scrcpy client. Keep SIMD enabled for H.264.
out="$PWD/mirror-assets"
src="$PWD/upstream-scrcpy"
mkdir -p "$out"
work=$(mktemp -d)
cd "$work"
prefix="$work/local"
jobs=$(nproc)
fetch() {
    curl -fsSL --retry 3 "$1" -o "$2"
    echo "$3  $2" | sha256sum -c -
}
fetch https://github.com/Genymobile/scrcpy/releases/download/v3.3.4/scrcpy-server-v3.3.4 server 8588238c9a5a00aa542906b6ec7e6d5541d9ffb9b5d0f6e1bc0e365e2303079e
fetch https://github.com/libsdl-org/SDL/archive/refs/tags/release-2.32.8.tar.gz sdl.tar.gz dd35e05644ae527848d02433bec24dd0ea65db59faecf1a0e5d1880c533dac2c
fetch https://ffmpeg.org/releases/ffmpeg-7.1.1.tar.xz ffmpeg.tar.xz 733984395e0dbbe5c046abda2dc49a5544e7e0e1e2366bba849222ae9e3a03b1
tar xf sdl.tar.gz
tar xf ffmpeg.tar.xz
export CFLAGS='-O2 -ffunction-sections -fdata-sections'
cd SDL-release-2.32.8
./configure --prefix="$prefix" --disable-shared --enable-static --enable-video-wayland --enable-video-x11 --disable-tests
make -j"$jobs" install
cd ../ffmpeg-7.1.1
./configure --prefix="$prefix" --disable-shared --enable-static --disable-programs --disable-doc \
    --disable-autodetect --disable-network --disable-avdevice --disable-avfilter --disable-swscale \
    --disable-everything --enable-decoder=h264,hevc,av1,opus,png --enable-parser=h264,png \
    --enable-demuxer=image2 --enable-protocol=file --enable-zlib --enable-swresample
make -j"$jobs" install
cd "$work"
export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
export LDFLAGS="-L$prefix/lib -Wl,--gc-sections"
meson setup build "$src" --buildtype=release --strip -Dcompile_server=false -Dportable=true \
    -Dstatic=true -Dv4l2=false -Dusb=false
ninja -C build
strip build/app/scrcpy
ldd build/app/scrcpy
build/app/scrcpy --version
gzip -9n < build/app/scrcpy > "$out/client.gz"
cp server "$out/server"
cp "$src/app/data/icon.png" "$out/icon.png"
cat "$src/LICENSE" SDL-release-2.32.8/LICENSE.txt ffmpeg-7.1.1/COPYING.LGPLv2.1 > "$out/licenses.txt"
du -h "$out"/*
