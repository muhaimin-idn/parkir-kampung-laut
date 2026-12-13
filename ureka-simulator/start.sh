#!/bin/sh
set -eu
cd "$(dirname "$0")"
# Jalankan source terbaru. Bundel `dist` dapat berisi binary simulator lama
# sehingga respons STATUS masih memakai empat bit.
exec cargo run --locked
