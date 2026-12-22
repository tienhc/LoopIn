#!/usr/bin/env bash
# Build portable LGPL FFmpeg and MIT Whisper helpers for native LoopIn packages.
set -euo pipefail
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
out="${1:-$repo/target/release/media-tools}"
cache="$repo/target/native-media-build/cache"
mkdir -p "$out" "$cache"
out="$(cd "$out" && pwd)"
work="$(mktemp -d "$repo/target/native-media-build/work.XXXXXXXX")"
prefix="$work/prefix"
mkdir -p "$prefix"
jobs="$(getconf _NPROCESSORS_ONLN 2>/dev/null || printf 4)"
if (( jobs > 8 )); then jobs=8; fi

digest() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | awk '{print $1}'
    else
        shasum -a 256 "$1" | awk '{print $1}'
    fi
}
fetch() {
    local name="$1" url="$2" hash="$3" file="$cache/$1"
    if [[ ! -f "$file" || "$(digest "$file")" != "$hash" ]]; then
        curl --fail --location --retry 3 --proto '=https' "$url" --output "$file.part"
        [[ "$(digest "$file.part")" == "$hash" ]] || { echo "Checksum mismatch: $name" >&2; exit 1; }
        mv "$file.part" "$file"
    fi
    tar -xf "$file" -C "$work"
}

fetch ffmpeg-7.1.3.tar.xz https://ffmpeg.org/releases/ffmpeg-7.1.3.tar.xz f0bf043299db9e3caacb435a712fc541fbb07df613c4b893e8b77e67baf3adbe
fetch libvpx-1.15.2.tar.gz https://codeload.github.com/webmproject/libvpx/tar.gz/refs/tags/v1.15.2 26fcd3db88045dee380e581862a6ef106f49b74b6396ee95c2993a260b4636aa
fetch opus-1.5.2.tar.gz https://downloads.xiph.org/releases/opus/opus-1.5.2.tar.gz 65c1d2f78b9f2fb20082c38cbe47c951ad5839345876e46941612ee87f9a7ce1
fetch whisper-1.8.3.tar.gz https://codeload.github.com/ggml-org/whisper.cpp/tar.gz/refs/tags/v1.8.3 870ba21409cdf66697dc4db15ebdb13bc67037d76c7cc63756c81471d8f1731a

os="$(uname -s)"
vpx_target=()
opus_target=()
ffmpeg_target=()
whisper_target=()
ext=""
case "$os" in
    Darwin)
        export MACOSX_DEPLOYMENT_TARGET=14.2
        whisper_target=(-DCMAKE_OSX_DEPLOYMENT_TARGET=14.2 -DCMAKE_OSX_ARCHITECTURES="$(uname -m)")
        ;;
    MINGW*|MSYS*|UCRT*)
        # Windows packages are built from the UCRT64 MSYS2 toolchain.
        vpx_target=(--target=x86_64-win64-gcc)
        opus_target=(--host=x86_64-w64-mingw32)
        ffmpeg_target=(--target-os=mingw32 --arch=x86_64 --extra-ldflags=-static)
        whisper_target=(-DCMAKE_EXE_LINKER_FLAGS=-static)
        ext=".exe"
        ;;
    *) echo "Unsupported media build host: $os" >&2; exit 1 ;;
esac

(
    cd "$work/libvpx-1.15.2"
    ./configure --prefix="$prefix" --enable-static --disable-shared --disable-examples --disable-tools --disable-unit-tests --disable-docs "${vpx_target[@]}"
    make -j"$jobs"
    make install
)
(
    cd "$work/opus-1.5.2"
    ./configure --prefix="$prefix" --enable-static --disable-shared --disable-extra-programs --disable-doc "${opus_target[@]}"
    make -j"$jobs"
    make install
)
(
    cd "$work/ffmpeg-7.1.3"
    export PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
    export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
    ./configure --prefix="$prefix" --enable-static --disable-shared --disable-autodetect \
        --disable-network --disable-ffplay --disable-ffprobe --disable-doc --disable-debug \
        --enable-libvpx --enable-libopus --pkg-config-flags=--static "${ffmpeg_target[@]}"
    make -j"$jobs"
    cp "ffmpeg$ext" "$out/ffmpeg$ext"
)
cmake -S "$work/whisper.cpp-1.8.3" -B "$work/whisper-build" -G Ninja \
    -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF \
    -DGGML_NATIVE=OFF -DGGML_METAL=OFF -DGGML_OPENMP=OFF \
    -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_EXAMPLES=ON "${whisper_target[@]}"
cmake --build "$work/whisper-build" --target whisper-cli --parallel "$jobs"
cp "$work/whisper-build/bin/whisper-cli$ext" "$out/whisper-cli$ext"

cp "$work/ffmpeg-7.1.3/COPYING.LGPLv2.1" "$out/FFMPEG-COPYING.LGPLv2.1.txt"
cp "$work/ffmpeg-7.1.3/COPYING.LGPLv3" "$out/FFMPEG-COPYING.LGPLv3.txt"
cp "$work/libvpx-1.15.2/LICENSE" "$out/LIBVPX-LICENSE.txt"
cp "$work/libvpx-1.15.2/PATENTS" "$out/LIBVPX-PATENTS.txt"
cp "$work/opus-1.5.2/COPYING" "$out/OPUS-LICENSE.txt"
cp "$work/whisper.cpp-1.8.3/LICENSE" "$out/WHISPER-LICENSE.txt"
cp "$repo/scripts/build-native-media.sh" "$out/MEDIA-BUILD.txt"
cat > "$out/MEDIA-SOURCES.txt" <<'EOF'
FFmpeg 7.1.3 (LGPL build): https://ffmpeg.org/releases/ffmpeg-7.1.3.tar.xz
libvpx 1.15.2: https://github.com/webmproject/libvpx/tree/v1.15.2
Opus 1.5.2: https://downloads.xiph.org/releases/opus/opus-1.5.2.tar.gz
whisper.cpp 1.8.3: https://github.com/ggml-org/whisper.cpp/tree/v1.8.3
The unmodified source archives and their SHA-256 values are specified in MEDIA-BUILD.txt.
FFmpeg licensing information: https://ffmpeg.org/legal.html
EOF
chmod +x "$out/ffmpeg$ext" "$out/whisper-cli$ext"
"$out/ffmpeg$ext" -hide_banner -encoders > "$work/encoders.txt"
grep -q 'libvpx' "$work/encoders.txt"
grep -q 'libopus' "$work/encoders.txt"
"$out/whisper-cli$ext" -h >/dev/null 2>&1
if [[ "$os" == Darwin ]]; then
    # Reject accidental links to Homebrew or ephemeral build directories.
    for tool in "$out/ffmpeg" "$out/whisper-cli"; do
        otool -L "$tool" | tail -n +2 | awk '{print $1}' | while read -r dependency; do
            case "$dependency" in /usr/lib/*|/System/Library/*) ;; *) echo "Non-system dependency: $dependency" >&2; exit 1 ;; esac
        done
    done
fi
echo "Native media helpers built in $out"
