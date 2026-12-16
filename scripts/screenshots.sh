#!/bin/bash
# Launches the app once per screen (on a demo index) and captures the window.
# Usage: scripts/screenshots.sh <index.db> <out-dir>
set -u
DB=$1; OUT=$2; APP=${APP:-target/release/bundle/macos/DriveAtlas.app/Contents/MacOS/drive-atlas}
mkdir -p "$OUT"
shot() { # name view query theme
  ATLAS_DEMO=1 ATLAS_DB=$DB ATLAS_START_VIEW=$2 ATLAS_START_QUERY=$3 ATLAS_THEME=$4 "$APP" >/dev/null 2>&1 &
  local pid=$!; sleep ${WAIT:-4}
  local wid; wid=$(swift scripts/winid.swift DriveAtlas) && screencapture -x -o -l "$wid" "$OUT/$1.png"
  kill $pid; wait $pid 2>/dev/null; sleep 1
}
shot dashboard dashboard "" light
shot dashboard-dark dashboard "" dark
shot duplicates duplicates "" light
shot similar duplicates "similar" light
shot space space "" light
shot search search "IMG_10" light
shot search-packages search "logicx" light
shot browse browse "Backup HDD" light
shot drives drives "" light
shot settings settings "" dark
