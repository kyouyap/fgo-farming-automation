"""Count registered reward variants in the first two visible loot rows."""
from pathlib import Path

import cv2

from vision.scenes import match


def read_loot(game, catalog):
    policy = catalog.get("loot")
    if policy is None:
        return None
    if not policy["templates"]:
        return {}
    root = Path(catalog["templates"])
    templates = [(key, quantity, root / f"loot-{key}-{quantity}.png")
                 for key, quantities in policy["templates"].items() for quantity in quantities]
    if any(not path.is_file() for _, _, path in templates):
        raise ValueError("registered loot template missing")

    # Mash's 1920x1080 result grid. Keep matching inside each slot so a
    # repeated thumbnail contributes one stack per position.
    game = cv2.resize(game, (1920, 1080), interpolation=cv2.INTER_AREA)
    if not match(game[:131, :1000], root / "loot-layout.png", threshold=.98):
        return None
    counts = {}
    for top in (131, 344):
        for left in (232, 438, 644, 851, 1057, 1263, 1469):
            slot = game[top:top + 194, left:left + 177]
            found = [(key, quantity) for key, quantity, path in templates
                     if match(slot, path, threshold=.98)]
            if len(found) > 1:
                return None
            if found:
                key, quantity = found[0]
                counts[key] = counts.get(key, 0) + quantity
    return counts
