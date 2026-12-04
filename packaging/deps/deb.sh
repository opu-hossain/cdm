#!/usr/bin/env bash
# Install Debian and Ubuntu build dependencies.
set -euo pipefail
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
    build-essential cmake pkg-config file git \
    libnotify-dev libsdl2-dev libepoxy-dev libgl1-mesa-dev libglib2.0-dev \
    libcurl4-openssl-dev libsqlite3-dev libssl-dev libxml2-dev \
    libcriterion-dev python3 \
    libxkbcommon-dev libxkbcommon-x11-dev libxcb1-dev libxau-dev libxdmcp-dev \
    libwayland-dev libfontconfig1-dev libfreetype-dev
