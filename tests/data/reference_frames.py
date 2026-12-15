"""Build a private differential test manifest from saved JP screenshots only."""
import argparse
import json
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parents[2]))
from vision.worker import Recognizer, recognize


def reference_catalog(base, index, variant):
    return dict(
        templates=str(base / f"templates-{variant}"),
        mirrored=True, party=str(base / "party-melu.png"),
        candidates=index["servants"], read_details=True,
        ce=index["ces"]["黒の聖杯"], min_level=120,
        friend_template_height=index["friend_template_height"],
        player_aliases=index["player_aliases"],
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--karna", nargs="+", required=True, type=Path)
    parser.add_argument("--melu", nargs="+", required=True, type=Path)
    args = parser.parse_args()
    base = Path(".local")
    index = json.loads((base / "catalog.json").read_text())
    reader = Recognizer()
    try:
        for variant, frames in vars(args).items():
            catalog = reference_catalog(base, index, variant)
            for frame in frames:
                expected = recognize(reader, frame.read_bytes(), catalog, [0, 0])
                print(json.dumps(dict(frame=str(frame), variant=variant, expected=expected),
                                 ensure_ascii=False, allow_nan=False))
    finally:
        reader.close()


if __name__ == "__main__":
    main()
