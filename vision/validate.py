"""Validate user-provided crops before starting an input-capable session."""
import json
from pathlib import Path
import sys

import cv2


def valid_box(box):
    return (isinstance(box, list) and len(box) == 4
            and all(type(v) in (int, float) and 0 <= v <= 1 for v in box)
            and min(box[2:]) > 0 and box[0]+box[2] <= 1 and box[1]+box[3] <= 1)


def errors(spec):
    for file in spec["images"]:
        img = cv2.imread(file) if Path(file).is_file() else None
        if img is None or max(cv2.meanStdDev(img)[1].ravel()) < 3:
            yield file
    if spec["keys"]:
        counts = Path(spec["counts"])
        try:
            boxes = json.loads(counts.read_text())
        except (ValueError, OSError):
            boxes = {}
        for key in ["ap", *spec["keys"]]:
            if not isinstance(boxes, dict) or not valid_box(boxes.get(key)):
                yield f"{counts} ({key})"


if __name__ == "__main__":
    invalid = list(errors(json.loads(sys.argv[1])))
    if invalid:
        sys.exit("\n".join(invalid))
