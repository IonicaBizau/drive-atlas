#!/bin/bash
# Builds the demo index used for screenshots. Usage: scripts/build_demo.sh <dir>
set -e
D=${1:?demo dir}; A=${ATLAS:-./target/release/atlas}
python3 scripts/make_demo.py "$D" >/dev/null
for d in "Photo Archive" "Backup HDD" "Work SSD"; do
  $A --db "$D/index.db" --settings /nonexistent index "$D/drives/$d" --as-volume "$d" >/dev/null 2>&1
done
$A --db "$D/index.db" --settings /nonexistent dupes --limit 0 >/dev/null 2>&1
mv "$D/drives/Photo Archive" "$D/unplugged-photo-archive"   # simulate an unplugged drive
echo "$D/index.db"
