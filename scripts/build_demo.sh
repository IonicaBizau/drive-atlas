#!/bin/bash
# Builds the demo index used for screenshots. Usage: scripts/build_demo.sh <dir>
set -e
D=${1:?demo dir}; A=${ATLAS:-./target/release/atlas}
python3 scripts/make_demo.py "$D" >/dev/null
for d in "Photo Archive" "Backup HDD" "Work SSD"; do
  $A --db "$D/index.db" --settings /nonexistent index "$D/drives/$d" --as-volume "$d" >/dev/null 2>&1
done
$A --db "$D/index.db" --settings /nonexistent dupes --limit 0 >/dev/null 2>&1
# Synthetic history (demo only): drives grew over the last six months.
sqlite3 "$D/index.db" "
  WITH RECURSIVE m(k) AS (SELECT 1 UNION ALL SELECT k+1 FROM m WHERE k<6)
  INSERT INTO history(volume_id, ts, indexed_bytes, files, used_bytes)
  SELECT h.volume_id, h.ts - k*30*86400,
         CAST(h.indexed_bytes * (1.0 - 0.06*k - 0.01*((k*7+h.volume_id) % 3)) AS INTEGER),
         MAX(1, h.files - k*9), h.used_bytes
  FROM history h, m;"
mv "$D/drives/Photo Archive" "$D/unplugged-photo-archive"   # simulate an unplugged drive
echo "$D/index.db"
