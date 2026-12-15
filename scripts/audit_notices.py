"""Report local dependency and asset evidence without building or contacting upstreams."""

import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys

from fga_audit import SHA as FGA_SHA


ROOT = Path(__file__).resolve().parents[1]
TARGET = "aarch64-apple-darwin"
MODELS = "sidecar/cv-runtime/models"
NOTICE_NAME = re.compile(
    r"(licen[cs]e|notice|copyright|copying|unlicense|third[_ -]?party)([-_. ]|$)", re.I,
)
ASSET_SUFFIXES = {
    ".avif", ".bmp", ".gif", ".ico", ".jpeg", ".jpg", ".onnx", ".pdf", ".png", ".svg",
    ".tflite", ".tiff", ".traineddata", ".webp",
}


def run(*args):
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_OPTIONAL_LOCKS="0")
    result = subprocess.run(args, cwd=ROOT, env=env, capture_output=True)
    if result.returncode:
        raise ValueError(f"failed: {' '.join(args)}")
    return result.stdout


def cargo_inventory():
    metadata = json.loads(run(
        "cargo", "metadata", "--format-version", "1", "--locked", "--offline",
        "--filter-platform", TARGET,
    ))
    graph = metadata["resolve"]
    nodes = {node["id"]: node for node in graph["nodes"]}
    direct = set(nodes[graph["root"]]["dependencies"])
    packages = sorted(
        (p for p in metadata["packages"] if p["id"] in nodes and p["id"] != graph["root"]),
        key=lambda p: (p["name"], p["version"], p["id"]),
    )
    lines = [
        f"## Cargo ({TARGET})",
        "",
        "| Crate | Version | Dependency | Declared license | Notice files in cache |",
        "| --- | --- | --- | --- | --- |",
    ]
    for package in packages:
        source = Path(package["manifest_path"]).parent
        name, version = package["name"], package["version"]
        license_file = package["license_file"]
        files = {
            path.name for path in source.iterdir()
            if path.is_file() and NOTICE_NAME.match(path.name)
        }
        if license_file and (source / license_file).is_file():
            files.add(str(Path(license_file).name))
        texts = ", ".join(f"`{filename}`" for filename in sorted(files)) or "Not found"
        license_name = package["license"] or ("See license file" if license_file else "Undeclared")
        dependency = "Direct" if package["id"] in direct else "Transitive"
        link = f"[{name}](https://docs.rs/crate/{name}/{version}/source/)"
        lines.append(f"| {link} | {version} | {dependency} | {license_name} | {texts} |")

    ort = next(p for p in packages if p["name"] == "ort-sys")
    dist = Path(ort["manifest_path"]).parent / "build/download/dist.txt"
    url, sha = next(
        row.split()[2:] for row in dist.read_text().splitlines()
        if row.split()[:2] == ["none", TARGET]
    )
    lines.extend([
        "", "## Native ONNX Runtime default download", "",
        f"- [ort-sys default archive]({url})",
        f"- SHA-256 `{sha}`",
    ])
    return lines


def upstream_inventory():
    pins = json.loads((ROOT / "upstream.lock.json").read_text())
    inputs = (
        ("mash", ".local/upstream/mash", pins["mash"]["sha"], (
            "LICENSE", "THIRD_PARTY_NOTICES", f"{MODELS}/LICENSE",
            f"{MODELS}/MODEL_LICENSES.md", f"{MODELS}/sources.json",
        )),
        ("mirror", ".local/upstream/mirror", pins["mirror"]["sha"], ("LICENSE",)),
        ("fga", ".local/fga-notice", FGA_SHA, ("LICENSE",)),
    )
    local_notice = " ".join((ROOT / "THIRD_PARTY_NOTICES.md").read_text().split())
    lines = [
        "## Pinned upstream notices",
        "",
        "| Project | Commit | File | SHA-256 |",
        "| --- | --- | --- | --- |",
    ]
    for project, path, sha, filenames in inputs:
        git = ("git", "-C", path)
        if project != "fga" and (
            run(*git, "rev-parse", "--show-prefix", "HEAD").strip() != sha.encode()
            or run(*git, "status", "--porcelain", "--untracked-files=no")
        ):
            raise ValueError(f"{project} checkout is modified or differs from its pin")
        for file in filenames:
            contents = run(*git, "show", f"{sha}:{file}")
            if project in {"mash", "fga"} and file == "LICENSE":
                if " ".join(contents.decode().split()) not in local_notice:
                    raise ValueError(f"the {project} MIT text differs from THIRD_PARTY_NOTICES.md")
            lines.append(f"| {project} | `{sha}` | `{file}` | `{hashlib.sha256(contents).hexdigest()}` |")
    return lines


def resource_inventory():
    models = ROOT / ".local/upstream/mash" / MODELS
    sources = json.loads((models / "sources.json").read_text())
    lines = [
        "## Mash OCR resources",
        "",
        f"Mash declares {sources['license']}. [Recorded source]({sources['source']}).",
        "",
        "| File | Bytes | SHA-256 |",
        "| --- | --- | --- |",
    ]
    for name, expected in sorted(sources["files"].items()):
        contents = (models / name).read_bytes()
        actual = hashlib.sha256(contents).hexdigest()
        if actual != expected["sha256"] or len(contents) != expected["bytes"]:
            raise ValueError(f"Mash resource differs from sources.json: {name}")
        lines.append(f"| `{name}` | {len(contents)} | `{actual}` |")

    lines.extend(["", "## Git-tracked asset files", "", "| File | SHA-256 |", "| --- | --- |"])
    for name in run("git", "ls-tree", "-rz", "--name-only", "HEAD").decode().split("\0"):
        if Path(name).suffix.lower() in ASSET_SUFFIXES:
            contents = run("git", "show", f"HEAD:{name}")
            lines.append(f"| `{name}` | `{hashlib.sha256(contents).hexdigest()}` |")
    return lines


def main():
    try:
        sections = [upstream_inventory(), cargo_inventory(), resource_inventory()]
    except (OSError, ValueError, StopIteration, KeyError) as error:
        print(f"Notice audit failed ({type(error).__name__}): {error}", file=sys.stderr)
        return 1
    title = "# Local third-party notice audit"
    print("\n\n".join([title, *("\n".join(lines) for lines in sections)]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
