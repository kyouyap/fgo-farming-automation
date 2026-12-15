"""Offline only. Simulate the changed target and cooldown on Mash JP captures."""
from pathlib import Path
import sys

import cv2

base = Path(".local/upstream/mash/sidecar/cv-code/tests/test_data/screenshots/battle")
out = Path(sys.argv[1])


def save(name, image):
    assert cv2.imwrite(str(out / (name + ".png")), image)


closed = cv2.imread(str(base / "scene/wave_1_of_3.png"))
opened = cv2.imread(str(base / "actions/equipment.png"))
save("initial", closed)
for frame in (closed, opened):
    # Move the target halo from the right class icon to the center one.
    frame[:160, 500:670], frame[:160, 1000:1170] = (
        frame[:160, 1000:1170].copy(), frame[:160, 500:670].copy())
save("center", closed)
save("opened", opened)
save("master-ready-1", opened[565:690, 1752:1876])
# Use an already-spent servant icon as a stand-in for a master cooldown.
opened[565:690, 1752:1876] = opened[1095:1220, 85:209]
save("master-spent-1", opened[565:690, 1752:1876])
save("spent", opened)
