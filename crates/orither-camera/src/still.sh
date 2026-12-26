#!/bin/sh
# Draws the words of the camera's still picture (ImageMagick, Noto Sans), next to this file.
cd "$(dirname "$0")" && magick -size 880x128 -background black -fill white -font "${1:-Noto-Sans-Regular}" -pointsize 40 -gravity center \
  "label:No picture from your phone.\nOpen Orither to see why." -colorspace gray -depth 8 gray:still.gray
