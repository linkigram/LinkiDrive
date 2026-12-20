#!/usr/bin/env bash
set -euo pipefail
app=app.linki.drive
check_login() {
  adb shell am force-stop "$app"
  adb shell am start -W "$app/.MainActivity"
  for attempt in $(seq 1 15); do
    if adb shell uiautomator dump /sdcard/screen.xml >/dev/null; then
      adb shell cat /sdcard/screen.xml >screen.xml
      if grep -q 'Telegram' screen.xml; then
        if [[ "$1" == previous ]] || (grep -q 'TG WS Proxy' screen.xml && grep -q 'checked="true"' screen.xml); then
          echo "Verified $1 login screen"
          return 0
        fi
      fi
    fi
    sleep 2
  done
  echo 'Login screen check failed'
  adb shell pidof "$app" >/dev/null || echo 'App process not running'
  exit 1
}
if [[ -f previous/LinkiDrive-0.1.0.apk ]]; then
  adb install previous/LinkiDrive-0.1.0.apk
  check_login previous
fi
adb install -r LinkiDrive-0.1.0.apk
check_login current
check_login restart
