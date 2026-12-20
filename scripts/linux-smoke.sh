#!/usr/bin/env bash
set -euo pipefail
export XDG_RUNTIME_DIR="$(mktemp -d)"
export LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_DMABUF_RENDERER=1
openssl rand -hex 32 | gnome-keyring-daemon --unlock --components=secrets >/dev/null
./squashfs-root/AppRun --check-startup
