"""Check that every pinned FGA setting has one documented migration assessment."""
import argparse
from collections import Counter
import csv
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
INVENTORY = ("issue", "source", "key")
COVERAGE = (*INVENTORY, "status", "equivalent", "evidence", "remaining")
STATUSES = ("matched", "partial", "platform", "missing", "restricted")


def read_rows(path, header):
    with path.open(encoding="utf-8", newline="") as source:
        reader = csv.reader(source, delimiter="\t", strict=True)
        if next(reader, None) != list(header):
            raise ValueError(f"{path}: expected columns {', '.join(header)}")
        rows = {}
        for line, values in enumerate(reader, 2):
            if len(values) != len(header) or any(not v.strip() for v in values):
                raise ValueError(f"{path}:{line}: incomplete row")
            row = dict(zip(header, values))
            identity = (row["source"], row["key"])
            if identity in rows:
                raise ValueError(f"{path}:{line}: duplicate {':'.join(identity)}")
            rows[identity] = row
    if not rows:
        raise ValueError(f"{path}: no settings")
    return rows


def check(settings, coverage):
    inventory = read_rows(settings, INVENTORY)
    assessment = read_rows(coverage, COVERAGE)
    errors = []
    for label, identities in [
        ("missing assessment", inventory.keys() - assessment.keys()),
        ("unexpected setting", assessment.keys() - inventory.keys()),
    ]:
        errors.extend(f"{label}: {source}:{key}" for source, key in sorted(identities))
    for identity, row in assessment.items():
        if identity in inventory and row["issue"] != inventory[identity]["issue"]:
            errors.append(f"{row['key']}: issue differs from settings.tsv")
        if row["status"] not in STATUSES:
            errors.append(f"{row['key']}: unknown status {row['status']}")
        for item in row["evidence"].split(","):
            path = Path(item.strip())
            if not (ROOT / path).resolve().is_relative_to(ROOT) or not (ROOT / path).is_file():
                errors.append(f"{row['key']}: invalid evidence path {item}")
    if errors:
        raise ValueError("\n".join(errors))
    return len(inventory), Counter(row["status"] for row in assessment.values())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--settings", type=Path, default=ROOT / "docs/epic2/settings.tsv")
    parser.add_argument("--coverage", type=Path, default=ROOT / "docs/epic2/settings-coverage.tsv")
    args = parser.parse_args()
    try:
        count, statuses = check(args.settings, args.coverage)
    except (OSError, ValueError, csv.Error) as error:
        parser.exit(1, f"{error}\n")
    print(f"settings {count}")
    for status in STATUSES:
        print(f"{status} {statuses[status]}")


if __name__ == "__main__":
    main()
