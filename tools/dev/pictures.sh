#!/bin/bash
# Makes the pictures of the README in docs/pictures/, with made-up data and without a phone. Needs Plasma 6 and ffmpeg.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/../.."
I=android/app/build/screens; P=docs/pictures; T=$(mktemp -d); trap 'rm -rf "$T"' EXIT; mkdir -p $P
SCREENS=film,chat,controls,downloads,lamps tools/dev/screens.sh
T=60 tools/dev/desktop.sh tools/dev/desktop/steps-readme.sh
say() { ffmpeg -v error -y "$@"; }
say -framerate 10 -i $I/film/%03d.png -vf "scale=340:-1:flags=lanczos,split[a][b];[a]palettegen=max_colors=96:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle" $P/demo.gif
# Four pages beside each other, with a little air.
one="scale=390:-1:flags=lanczos,crop=390:'min(ih,844)':0:0,pad=414:868:12:12:0x05060b"
say -i $I/chat.png -i $I/controls.png -i $I/downloads.png -i $I/lamps.png -filter_complex "[0]$one[a];[1]$one[b];[2]$one[c];[3]$one[d];[a][b][c][d]hstack=4" -frames:v 1 $P/app.png
say -i .toolchain/dev-out/desktop/readme.png -vf crop=940:830:20:45 -frames:v 1 $P/widget.png
# What others see when somebody shares the link: 1280 by 640.
say -i $I/chat.png -i $I/controls.png -i $I/downloads.png -filter_complex "color=0x0b0d18:s=1280x640:d=1[bg];[0]scale=296:-1,crop=296:600:0:0[a];[1]scale=296:-1,crop=296:600:0:0[b];[2]scale=296:-1,crop=296:600:0:0[c];[bg][a]overlay=330:40[x];[x][b]overlay=644:40[y];[y][c]overlay=958:40,drawtext=fontfile=android/app/src/main/res/font/ui.ttf:text=LinkAgent:fontsize=48:fontcolor=white:x=40:y=230,drawtext=fontfile=android/app/src/main/res/font/ui.ttf:text='Your Linux laptop':fontsize=26:fontcolor=0xb9a7f5:x=42:y=300,drawtext=fontfile=android/app/src/main/res/font/ui.ttf:text='and Android phone':fontsize=26:fontcolor=0xb9a7f5:x=42:y=336,drawtext=fontfile=android/app/src/main/res/font/ui.ttf:text='in one chat':fontsize=26:fontcolor=0xb9a7f5:x=42:y=372" -frames:v 1 $P/share.png
ls -l $P
