#!/usr/bin/env bash
# Construit les bibliothèques FFmpeg livrées avec Vids, depuis les sources officielles.
#
#   ./construire.sh linux     pour les essais sur Linux
#   ./construire.sh windows   les DLL de l'application, compilées depuis Linux avec mingw-w64
#
# Résultat dans sortie-<cible>/ (bin, include, lib) ; TRAVAIL change le dossier de travail.
# Chaque source est figée : une archive par son SHA-256, un dépôt git par l'identifiant exact de son commit.
# FFmpeg est construit sans réseau, sans programme et sans périphérique : que des bibliothèques qui lisent et écrivent
# des fichiers. Licence de l'ensemble : GPL version 3 (x264 et x265 sont en GPL-2.0-or-later).
#
# Paquets Ubuntu : build-essential nasm meson ninja-build cmake pkg-config autoconf automake libtool git curl
#                  et pour Windows : mingw-w64 llvm
set -euo pipefail
CIBLE="${1:?linux ou windows}"
ICI="$(cd "$(dirname "$0")" && pwd)"
TRAVAIL="${TRAVAIL:-$ICI/travail}"
SRC="$TRAVAIL/sources"; OBJ="$TRAVAIL/$CIBLE"; P="$OBJ/prefixe"; SORTIE="$ICI/sortie-$CIBLE"
J="${J:-$(nproc)}"
mkdir -p "$SRC" "$OBJ" "$P/lib/pkgconfig"
JOURNAL="$OBJ/journal.log"; : > "$JOURNAL"
trap 'tail -40 "$JOURNAL" >&2' ERR
set -E

archive() { # nom sha256 adresse [adresses de secours]
  local nom="$1" sha="$2" f="$SRC/$1.${3##*.}" essai url; shift 2
  for essai in 1 2 3 4; do
    for url in "$@"; do
      [[ -f "$f" ]] || curl -fsSL --retry 2 --retry-all-errors --connect-timeout 20 --max-time 300 "$url" -o "$f" || true
      echo "$sha  $f" | sha256sum -c --status 2>/dev/null && break 2
      # Un miroir peut répondre une page d'erreur : on demande ailleurs, sans jamais accepter un fichier différent.
      rm -f "$f"; echo "empreinte incorrecte : $url" >&2
    done
    [[ $essai == 4 ]] && exit 1; sleep $((essai * 5))
  done
  [[ -d "$OBJ/$nom" ]] || { mkdir "$OBJ/$nom"; tar -xf "$f" -C "$OBJ/$nom" --strip-components=1; }
}
depot() { # nom url commit [dossier voulu]
  if [[ ! -d "$SRC/$1" ]]; then
    git init -q "$SRC/$1.tmp"
    git -C "$SRC/$1.tmp" remote add origin "$2"
    if [[ -n "${4:-}" ]]; then git -C "$SRC/$1.tmp" sparse-checkout set "$4"; fi
    for essai in 1 2 3 4; do
      git -C "$SRC/$1.tmp" fetch -q --depth 1 --filter=blob:none origin "$3" && break
      [[ $essai == 4 ]] && exit 1; sleep $((essai * 5))
    done
    git -C "$SRC/$1.tmp" checkout -q "$3"
    mv "$SRC/$1.tmp" "$SRC/$1"
  fi
  [[ "$(git -C "$SRC/$1" rev-parse HEAD)" == "$3" ]] || { echo "commit inattendu : $1" >&2; exit 1; }
  [[ -d "$OBJ/$1" ]] || cp -a "$SRC/$1" "$OBJ/$1"
}
fait() { [[ -f "$OBJ/$1.fait" ]]; }
ok() { touch "$OBJ/$1.fait"; echo "✓ $1"; }

export PKG_CONFIG_LIBDIR="$P/lib/pkgconfig"
export CFLAGS="-O2 -fPIC" CXXFLAGS="-O2 -fPIC"
CMAKE=(-G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$P" -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF -DCMAKE_POLICY_VERSION_MINIMUM=3.5)
HOTE=() MESON=()
if [[ $CIBLE == windows ]]; then
  T=x86_64-w64-mingw32
  export CC=$T-gcc-posix CXX=$T-g++-posix AR=$T-gcc-ar-posix RANLIB=$T-gcc-ranlib-posix STRIP=$T-strip NM=$T-gcc-nm-posix RC=$T-windres
  CFLAGS="-O2" CXXFLAGS="-O2"
  HOTE=(--host=$T)
  CMAKE+=(-DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_C_COMPILER=$CC -DCMAKE_CXX_COMPILER=$CXX -DCMAKE_RC_COMPILER=$RC -DCMAKE_FIND_ROOT_PATH="$P" -DCMAKE_ASM_NASM_COMPILER=nasm)
  cat > "$OBJ/meson.ini" <<FIN
[binaries]
c = '$CC'
cpp = '$CXX'
ar = '$AR'
strip = '$STRIP'
windres = '$RC'
nasm = 'nasm'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
FIN
  MESON=(--cross-file "$OBJ/meson.ini")
fi

archive ffmpeg 8155bdaf6640bfcec206d543a152832d1737a225eb64edf7d9e4f912f0f04bac \
  https://ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz \
  https://www.ffmpeg.org/releases/ffmpeg-8.1.4.tar.xz
archive zlib 9a93b2b7dfdac77ceba5a558a580e74667dd6fede4585b91eefb60f03b72df23 \
  https://github.com/madler/zlib/releases/download/v1.3.1/zlib-1.3.1.tar.gz \
  https://zlib.net/fossils/zlib-1.3.1.tar.gz
archive opus 6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1 \
  https://downloads.xiph.org/releases/opus/opus-1.6.1.tar.gz \
  https://ftp.osuosl.org/pub/xiph/releases/opus/opus-1.6.1.tar.gz
archive lame ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e \
  https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz \
  https://deb.debian.org/debian/pool/main/l/lame/lame_3.100.orig.tar.gz
archive dav1d bf6e056c1260cd0de03bacc41a49c738809750c7c3544ec2629070dc512562b7 \
  https://downloads.videolan.org/pub/videolan/dav1d/1.6.0/dav1d-1.6.0.tar.xz \
  https://download.videolan.org/pub/videolan/dav1d/1.6.0/dav1d-1.6.0.tar.xz
depot x264 https://code.videolan.org/videolan/x264.git b35605ace3ddf7c1a5d67a2eb553f034aef41d55
depot x265 https://bitbucket.org/multicoreware/x265_git.git 1d117bed4747758b51bd2c124d738527e30392cb
depot svtav1 https://gitlab.com/AOMediaCodec/SVT-AV1.git b33dcc56cc64fcb3b3569094af8ab1d0d81ab4c1
depot vpx https://github.com/webmproject/libvpx 1024874c5919305883187e2953de8fcb4c3d7fa6
depot nvcodec https://github.com/FFmpeg/nv-codec-headers c69278340ab1d5559c7d7bf0edf615dc33ddbba7

fait zlib || (cd "$OBJ/zlib"
  if [[ $CIBLE == windows ]]; then make -f win32/Makefile.gcc -j"$J" PREFIX=$T- CC=$CC libz.a >>"$JOURNAL"; cp libz.a "$P/lib/"; mkdir -p "$P/include"; cp zlib.h zconf.h "$P/include/"
    printf 'prefix=%s\nName: zlib\nDescription: zlib\nVersion: 1.3.1\nLibs: -L%s/lib -lz\nCflags: -I%s/include\n' "$P" "$P" "$P" > "$P/lib/pkgconfig/zlib.pc"
  else ./configure --prefix="$P" --static >>"$JOURNAL"; make -j"$J" install >>"$JOURNAL"; fi; ok zlib)
fait opus || (cd "$OBJ/opus"; ./configure --prefix="$P" "${HOTE[@]}" --disable-shared --enable-static --with-pic --disable-doc --disable-extra-programs CFLAGS="$CFLAGS -U_FORTIFY_SOURCE" >>"$JOURNAL"; make -j"$J" install >>"$JOURNAL"; ok opus)
fait lame || (cd "$OBJ/lame"; ./configure --prefix="$P" "${HOTE[@]}" --disable-shared --enable-static --with-pic --disable-frontend --disable-decoder --enable-nasm CFLAGS="$CFLAGS -std=gnu17 -Wno-error" >>"$JOURNAL" 2>&1; make -j"$J" install >>"$JOURNAL" 2>&1; ok lame)
fait dav1d || (cd "$OBJ/dav1d"; meson setup b "${MESON[@]}" --prefix="$P" --libdir=lib --buildtype=release --default-library=static -Denable_tools=false -Denable_tests=false >>"$JOURNAL"; ninja -C b -j"$J" install >>"$JOURNAL"; ok dav1d)
fait x264 || (cd "$OBJ/x264"; O=(); [[ $CIBLE == windows ]] && O=(--host=x86_64-w64-mingw32 --cross-prefix=x86_64-w64-mingw32-)
  ./configure --prefix="$P" "${O[@]}" --enable-static --enable-pic --disable-cli --disable-opencl --bit-depth=8 >>"$JOURNAL"; make -j"$J" install >>"$JOURNAL" 2>&1; ok x264)
fait x265 || (cd "$OBJ/x265"
  # x265 lit sa version dans les étiquettes du dépôt, qu'un clone d'un seul commit n'a pas.
  rm -rf .git; printf 'repositorychangeset: 1d117be\nreleasetagdistance: 0\nreleasetag: 4.1\n' > x265Version.txt
  # CMake 4 refuse ces deux réglages d'un autre âge ; ils ne concernent que macOS et de vieux scripts.
  sed -i -E 's/cmake_policy\(SET (CMP0025|CMP0054) OLD\)/cmake_policy(SET \1 NEW)/' source/CMakeLists.txt
  cmake -S source -B b "${CMAKE[@]}" -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_PIC=ON -DENABLE_LIBNUMA=OFF >>"$JOURNAL" 2>&1; ninja -C b -j"$J" install >>"$JOURNAL"
  printf 'prefix=%s\nName: x265\nDescription: x265\nVersion: 4.1\nLibs: -L%s/lib -lx265\nLibs.private: -lstdc++ -lm\nCflags: -I%s/include\n' "$P" "$P" "$P" > "$P/lib/pkgconfig/x265.pc"; ok x265)
fait svtav1 || (cd "$OBJ/svtav1"; cmake -S . -B b "${CMAKE[@]}" -DBUILD_APPS=OFF -DBUILD_DEC=OFF -DBUILD_TESTING=OFF -DSVT_AV1_LTO=OFF >>"$JOURNAL"; ninja -C b -j"$J" install >>"$JOURNAL"; ok svtav1)
fait vpx || (cd "$OBJ/vpx"; O=(--target=x86_64-linux-gcc); [[ $CIBLE == windows ]] && { export CROSS=x86_64-w64-mingw32-; O=(--target=x86_64-win64-gcc); }
  ./configure --prefix="$P" "${O[@]}" --as=nasm --enable-pic --disable-shared --enable-static --disable-examples --disable-tools --disable-docs --disable-unit-tests --disable-vp8-decoder --disable-vp9-decoder --enable-vp9-highbitdepth >>"$JOURNAL"; make -j"$J" install >>"$JOURNAL"; ok vpx)
fait nvcodec || (cd "$OBJ/nvcodec"; make PREFIX="$P" install >>"$JOURNAL"; ok nvcodec)
MATERIEL=(--enable-ffnvcodec --enable-nvenc)
if [[ $CIBLE == windows ]]; then
  depot amf https://github.com/GPUOpen-LibrariesAndSDKs/AMF 57ee0cfb0e1a08d9041f77435653794c1b012be0 amf/public/include
  depot vpl https://github.com/intel/libvpl 2274efcd3672b43297ef774f332e1fed6781381c
  fait amf || { mkdir -p "$P/include/AMF"; cp -a "$OBJ/amf/amf/public/include/." "$P/include/AMF/"; ok amf; }
  fait vpl || (cd "$OBJ/vpl"; cmake -S . -B b "${CMAKE[@]}" -DBUILD_TESTS=OFF -DBUILD_EXAMPLES=OFF -DBUILD_TOOLS=OFF -DINSTALL_EXAMPLE_CODE=OFF -DMINGW_LIBS="-lole32" >>"$JOURNAL"; ninja -C b -j"$J" install >>"$JOURNAL"
    grep -q stdc++ "$P/lib/pkgconfig/vpl.pc" || sed -i 's/^Libs:.*/& -lstdc++ -lole32 -lgdi32 -luuid/' "$P/lib/pkgconfig/vpl.pc"; ok vpl)
  MATERIEL+=(--enable-amf --enable-libvpl --enable-mediafoundation --enable-d3d11va --enable-dxva2 --disable-d3d12va)
fi

if ! fait ffmpeg; then
  cd "$OBJ/ffmpeg"
  O=(--extra-ldflags="-L$P/lib")
  [[ $CIBLE == windows ]] && O=(--enable-cross-compile --arch=x86_64 --target-os=mingw32 --cross-prefix=$T- --cc=$CC --cxx=$CXX --windres=$RC
    --extra-ldflags="-L$P/lib -static -static-libgcc -static-libstdc++" --extra-libs="-lstdc++ -lwinpthread")
  # Pas de réseau, pas de périphérique, pas de filtre : ce que Vids fait lui-même n'est pas embarqué.
  ./configure --prefix="$SORTIE" "${O[@]}" --pkg-config=pkg-config --pkg-config-flags=--static --extra-cflags="-I$P/include" \
    --enable-gpl --enable-version3 --enable-shared --disable-static --disable-autodetect --disable-programs --disable-doc --disable-debug \
    --disable-network --disable-avdevice --disable-avfilter --disable-bsf=av1_metadata \
    --enable-zlib --enable-libx264 --enable-libx265 --enable-libsvtav1 --enable-libvpx --enable-libdav1d --enable-libopus --enable-libmp3lame \
    --disable-encoders --enable-encoder=libx264,libx265,libsvtav1,libvpx_vp9,aac,libopus,libmp3lame,flac,pcm_s16le,pcm_s24le,pcm_f32le,prores_ks,dnxhd,gif,png,mjpeg,ffv1,mpeg4 \
    --enable-encoder=h264_nvenc,hevc_nvenc,av1_nvenc,h264_amf,hevc_amf,av1_amf,h264_qsv,hevc_qsv,av1_qsv,h264_mf,hevc_mf \
    --disable-muxers --enable-muxer=mp4,mov,matroska,webm,gif,image2,wav,flac,mp3,ipod,ogg,opus,null \
    "${MATERIEL[@]}" > "$OBJ/ffmpeg-configure.log" || { tail -30 ffbuild/config.log; exit 1; }
  make -j"$J" > "$OBJ/ffmpeg-make.log" 2>&1 || { tail -30 "$OBJ/ffmpeg-make.log"; exit 1; }
  rm -rf "$SORTIE"; make install >>"$JOURNAL" 2>&1
  ok ffmpeg
fi

if [[ $CIBLE == windows ]]; then
  # Bibliothèques d'import lisibles par l'éditeur de liens de Visual Studio.
  for def in "$SORTIE"/lib/*.def; do
    nom="$(basename "$def" .def)"; nom="${nom%-*}"
    llvm-dlltool -m i386:x86-64 -d "$def" -D "$(basename "$def" .def).dll" -l "$SORTIE/lib/$nom.lib"
    rm -f "$SORTIE/bin/$nom.lib"
  done
  $STRIP "$SORTIE"/bin/*.dll
fi
cp "$OBJ/ffmpeg/COPYING.GPLv3" "$SORTIE/LICENCE-FFmpeg.txt"
(cd "$SORTIE"; find . -maxdepth 2 -type f \( -name '*.dll' -o -name '*.so.*' \) -exec sha256sum {} + | sort -k2 > SHA256SUMS.txt; cat SHA256SUMS.txt; du -ch bin/*.dll lib/*.so.*.* 2>/dev/null | tail -1 || true)
