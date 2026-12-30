#!/bin/sh
# Installs what the app needs on Ubuntu, once.
set -e
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq rustup build-essential pkg-config libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev libssl-dev libayatana-appindicator3-dev fonts-jetbrains-mono fonts-noto-color-emoji xvfb imagemagick xdotool > /tmp/apt.log 2>&1 || { tail -20 /tmp/apt.log; exit 1; }
rustup default stable
