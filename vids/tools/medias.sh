#!/usr/bin/env bash
# Fabrique les médias d'essai : rien à télécharger, aucun droit à gérer. ffmpeg doit être installé (celui du système).
# Usage : medias.sh <dossier>. Ne refait pas ce qui existe déjà.
set -euo pipefail
d="${1:?dossier}"
mkdir -p "$d"
cd "$d"
f() { ffmpeg -hide_banner -loglevel error -y "$@"; }
a() { [ -s "$1" ] && return 0; local n="$1"; shift; "$@" "tmp-$n"; mv "tmp-$n" "$n"; }
H264=(-c:v libx264 -preset veryfast -pix_fmt yuv420p -vf scale=out_color_matrix=bt709:out_range=tv -colorspace bt709 -color_primaries bt709 -color_trc bt709 -color_range tv)
AAC=(-c:a aac -b:a 160k)

# Un plan rouge, un vert, un bleu : on sait lequel est à l'écran à la couleur d'un pixel. Bip de 0,1 s à chaque seconde.
plan() { # nom couleur cadence durée fréquence
  a "$1" f -f lavfi -i "color=$2:s=1280x720:r=$3:d=$4[b];color=white:s=80x80:r=$3:d=$4[w];[b][w]overlay=x='mod(n*8,1200)':y=560" \
    -f lavfi -i "aevalsrc='0.4*sin(2*PI*$5*t)*lt(mod(t,1),0.1)':s=48000:d=$4:c=stereo" -shortest "${H264[@]}" -g 30 "${AAC[@]}" -movflags +faststart
}
plan rouge.mp4 0xC03030 30 6 880 &
plan vert.mp4 0x30A050 30 5 660 &
plan bleu.mp4 0x3050C0 30000/1001 4 440 &
wait
# Téléphone : filmé debout (rotation dans le fichier), cadence variable.
a telephone.mov bash -c 'ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=s=1280x720:r=60:d=4" -f lavfi -i "sine=f=520:d=4:r=44100" -vf "select='"'"'not(mod(n\,2))+gt(mod(n\,7)\,4)'"'"'" -fps_mode vfr -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -video_track_timescale 600 base-tel.mov && ffmpeg -hide_banner -loglevel error -y -display_rotation 90 -i base-tel.mov -c copy "$1" && rm base-tel.mov' _ &
a ecran.mkv f -f lavfi -i "testsrc2=s=1920x1080:r=25:d=5" -f lavfi -i "sine=f=300:d=5" "${H264[@]}" -c:a libopus &
a web.webm f -f lavfi -i "smptehdbars=s=960x540:r=24:d=3" -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 1M &
a musique.wav f -f lavfi -i "aevalsrc='0.22*sin(2*PI*220*t)*(0.6+0.4*sin(2*PI*2*t))+0.12*sin(2*PI*330*t)|0.22*sin(2*PI*277*t)*(0.6+0.4*sin(2*PI*2*t))':s=44100:d=30" &
a voix.m4a f -f lavfi -i "aevalsrc='0.35*sin(2*PI*180*t)*(0.5+0.5*sin(2*PI*5*t))*between(mod(t,4),1,3)+0.01*(random(0)-0.5)':s=48000:d=12" -c:a aac &
a photo.png f -f lavfi -i "gradients=s=1600x1200:c0=0xFFB03A:c1=0x5E2370:x0=0:y0=0:x1=1600:y1=1200:d=1:speed=0.00001" -frames:v 1 &
a fondvert.mp4 f -f lavfi -i "color=0x00B140:s=1280x720:r=30:d=4[b];color=0xE8B090:s=300x360:r=30:d=4[w];[b][w]overlay=x='420+n':y=180" "${H264[@]}" &
wait
[ -s casse.mp4 ] || head -c 40000 rouge.mp4 | tail -c 30000 > casse.mp4
ls -la
