#!/usr/bin/env bash
# Fabrique les médias d'essai : rien à télécharger, aucun droit à gérer. ffmpeg doit être installé (celui du système).
# Usage : medias.sh <dossier>. Ne refait pas ce qui existe déjà.
set -euo pipefail
# Le ffmpeg du système doit charger ses bibliothèques, pas celles que Vids fabrique.
unset LD_LIBRARY_PATH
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
# Caméscope : l'image commence un peu après le son, comme souvent.
a camescope.mts f -itsoffset 0.05 -i vert.mp4 -i vert.mp4 -map 0:v -map 1:a -c copy
# Entrelacé : une ligne sur deux a un cinquantième de seconde de retard, et la barre blanche bouge vite.
a entrelace.mts f -f lavfi -i "color=0x202020:s=1280x720:r=50:d=2[b];color=white:s=80x720:r=50:d=2[w];[b][w]overlay=x='mod(n*12,1200)':y=0,tinterlace=interleave_top,fieldorder=tff" -c:v mpeg2video -flags +ildct+ilme -b:v 20M
# Téléphone : filmé debout (rotation dans le fichier), cadence variable.
a telephone.mov bash -c 'ffmpeg -hide_banner -loglevel error -y -f lavfi -i "testsrc2=s=1280x720:r=60:d=4" -f lavfi -i "sine=f=520:d=4:r=44100" -vf "select='"'"'not(mod(n\,2))+gt(mod(n\,7)\,4)'"'"'" -fps_mode vfr -c:v libx264 -preset veryfast -pix_fmt yuv420p -c:a aac -video_track_timescale 600 base-tel.mov && ffmpeg -hide_banner -loglevel error -y -display_rotation 90 -i base-tel.mov -c copy "$1" && rm base-tel.mov' _ &
a ecran.mkv f -f lavfi -i "testsrc2=s=1920x1080:r=25:d=5" -f lavfi -i "sine=f=300:d=5" "${H264[@]}" -c:a libopus &
a web.webm f -f lavfi -i "smptehdbars=s=960x540:r=24:d=3" -c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 1M &
a musique.wav f -f lavfi -i "aevalsrc='0.22*sin(2*PI*220*t)*(0.6+0.4*sin(2*PI*2*t))+0.12*sin(2*PI*330*t)|0.22*sin(2*PI*277*t)*(0.6+0.4*sin(2*PI*2*t))':s=44100:d=30" &
a voix.m4a f -f lavfi -i "aevalsrc='0.35*sin(2*PI*180*t)*(0.5+0.5*sin(2*PI*5*t))*between(mod(t,4),1,3)+0.01*(random(0)-0.5)':s=48000:d=12" -c:a aac &
a photo.png f -f lavfi -i "gradients=s=1600x1200:c0=0xFFB03A:c1=0x5E2370:x0=0:y0=0:x1=1600:y1=1200:d=1:speed=0.00001" -frames:v 1 &
a fondvert.mp4 f -f lavfi -i "color=0x00B140:s=1280x720:r=30:d=4[b];color=0xE8B090:s=300x360:r=30:d=4[w];[b][w]overlay=x='420+n':y=180" "${H264[@]}" &
# Deux caméras sur la même scène : B démarre 1,4 s après A. Le son commun est une suite de coups irréguliers.
SCENE='0.5*sin(2*PI*700*t)*(between(t,0.3,0.42)+between(t,1.1,1.2)+between(t,1.75,1.8)+between(t,2.6,2.78)+between(t,3.05,3.1)+between(t,4.2,4.33)+between(t,4.61,4.7)+between(t,5.5,5.52)+between(t,6.1,6.3)+between(t,7.35,7.4)+between(t,7.6,7.75)+between(t,8.9,9))'
cam() { # nom couleur début durée souffle
  a "$1" f -f lavfi -i "color=$2:s=640x360:r=30:d=$4" -f lavfi -i "aevalsrc='$SCENE+$5*(random(0)-0.5)':s=48000:d=10" -filter_complex "[1:a]atrim=$3:$(echo "$3+$4" | bc),asetpts=PTS-STARTPTS[a]" -map 0:v -map "[a]" "${H264[@]}" "${AAC[@]}"
}
cam camera-a.mp4 0xC03030 0 10 0.02 &
cam camera-b.mp4 0x30A050 1.4 8 0.1 &
# Filmé à la main : un décor qui tremble. Et du HDR de téléphone (HLG, 10 bits), gris de référence à gauche, éclat à droite.
a tremble.mp4 f -f lavfi -i "mandelbrot=s=1600x900:start_scale=0.7:end_scale=0.7:rate=30:end_pts=1000" -t 3 -vf "eq=brightness=0.05,crop=1280:720:x='160+18*sin(n*1.9)+10*sin(n*0.83)':y='90+14*cos(n*1.7)'" "${H264[@]:0:6}" &
a hdr.mp4 f -f lavfi -i "color=0xBFBFBF:s=320x360:r=30:d=2,format=yuv420p10le[g];color=white:s=320x360:r=30:d=2,format=yuv420p10le[w];[g][w]hstack,setparams=color_primaries=bt2020:color_trc=arib-std-b67:colorspace=bt2020nc" -c:v libx265 -x265-params log-level=none -preset veryfast -pix_fmt yuv420p10le -tag:v hvc1 -color_primaries bt2020 -color_trc arib-std-b67 -colorspace bt2020nc -color_range tv &
# Une 4K à 60 images par seconde : trop lourde pour être lue telle quelle partout.
a lourd.mp4 f -f lavfi -i "color=0x3050C0:s=3840x2160:r=60:d=3" "${H264[@]}" &
wait
[ -s casse.mp4 ] || head -c 40000 rouge.mp4 | tail -c 30000 > casse.mp4
ls -la
