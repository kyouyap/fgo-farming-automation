"""Audit local dependency and asset evidence. Downloads require --fetch-notices."""

import argparse
import hashlib
import io
import json
import lzma
import os
from pathlib import Path
import re
import subprocess
import sys
import tarfile
from tempfile import NamedTemporaryFile
from urllib.request import urlopen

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

OBJC2_REPO = "madsmtm/objc2"
OBJC2_PINS = {
    ("block2", "0.6.2"): "b4167b582b2f75f9a1be75495c41b765344fd03c",
    ("dispatch2", "0.3.1"): "8852b424193ca41602281b3d7540d7c8ed51e49a",
    ("objc2", "0.6.5"): "d7d2fa23ceaa5e6096c923b081040e5d81b3b9df",
    ("objc2-encode", "4.1.0"): "8d214f5477365ffcbcbb7de058c86ed9a518efb7",
}
OBJC2_LICENSE_SHA = "7f976f7e9cb2d87df7230606feb932c3f21ac0e664045a775b600046ff850c54"
ORT_VERSION = "1.24.2"
ORT_COMMIT = "058787ceead760166e3c50a0a4cba8a833a6f53f"
PYKE_BUILD_COMMIT = "f267947bba782f315bd667b9b2a607ab51363445"
SPDX_COMMIT = "d46e94e2c78ceede1cfc63cfa0396472d2798d4c"
SUPPLEMENTAL_TEXTS = (
    ("Microsoft ONNX Runtime", "microsoft/onnxruntime", ORT_COMMIT, "LICENSE",
     "2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c"),
    ("Microsoft ONNX Runtime", "microsoft/onnxruntime", ORT_COMMIT, "ThirdPartyNotices.txt",
     "0e07b95f3a8d6230037707c5c4a2b554d12c4cb67369669ac255635528ffcee2"),
    ("Pyke build and patches", "pykeio/ort-artifacts", PYKE_BUILD_COMMIT, "LICENSE",
     "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
    ("SPDX reference", "spdx/license-list-data", SPDX_COMMIT, "text/MIT.txt",
     "b05785f9f18e6716bab63424b11454513b9943a222595b70411009202fc592b5"),
    ("SPDX reference", "spdx/license-list-data", SPDX_COMMIT, "text/Apache-2.0.txt",
     "074e6e32c86a4c0ef8b3ed25b721ca23aca83df277cd88106ef7177c354615ff"),
    ("SPDX reference", "spdx/license-list-data", SPDX_COMMIT, "text/Zlib.txt",
     "bfb1112d49db5b1daecdfef24bd7e2f3ea0bafb33aa67aa0ab51e2bf8407c03d"),
)


def run(*args):
    env = dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_OPTIONAL_LOCKS="0")
    result = subprocess.run(args, cwd=ROOT, env=env, capture_output=True)
    if result.returncode:
        raise ValueError(f"failed: {' '.join(args)}")
    return result.stdout


def checked_cache(name, url, expected_sha, fetch, max_bytes=1 << 20):
    path = ROOT / ".local/notice-sources" / name
    if path.is_file():
        with path.open("rb") as existing:
            contents = existing.read(max_bytes + 1)
        if len(contents) <= max_bytes and hashlib.sha256(contents).hexdigest() == expected_sha:
            return contents
        if not fetch:
            raise ValueError(f"cached SHA-256 does not match for {name}")
    elif not fetch:
        raise ValueError(f"missing {name}. Run scripts/audit_notices.py --fetch-notices")

    with urlopen(url, timeout=30) as response:
        contents = response.read(max_bytes + 1)
    if len(contents) > max_bytes or hashlib.sha256(contents).hexdigest() != expected_sha:
        raise ValueError(f"downloaded SHA-256 does not match for {name}")
    path.parent.mkdir(parents=True, exist_ok=True)
    with NamedTemporaryFile(dir=path.parent, delete=False) as staged:
        staged.write(contents)
    Path(staged.name).replace(path)
    return contents


def pinned_text(repo, commit, filename, sha, fetch):
    asset = f"{repo.replace('/', '--')}--{commit}--{Path(filename).name}"
    raw_url = f"https://raw.githubusercontent.com/{repo}/{commit}/{filename}"
    checked_cache(asset, raw_url, sha, fetch)
    return f"[{filename}](https://github.com/{repo}/blob/{commit}/{filename})"


def cargo_inventory(fetch):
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
    supplemental = [
        "## Pinned notice files",
        "",
        "| Component | Upstream text | SHA-256 |",
        "| --- | --- | --- |",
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
        commit = OBJC2_PINS.get((name, version))
        if commit:
            vcs = json.loads((source / ".cargo_vcs_info.json").read_text())
            if vcs["git"]["sha1"] != commit:
                raise ValueError(f"{name} {version} source commit differs from its notice pin")
            notice = pinned_text(OBJC2_REPO, commit, "LICENSE.md", OBJC2_LICENSE_SHA, fetch)
            supplemental.append(f"| {name} {version} | {notice} | `{OBJC2_LICENSE_SHA}` |")
            texts = f"{texts} (upstream notice verified)"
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
    if f"/ms@{ORT_VERSION}/" not in url:
        raise ValueError("ort-sys archive version differs from the ONNX Runtime notice pin")
    archive_bytes = checked_cache(f"onnxruntime-{sha}.tar.lzma2", url, sha, fetch, 12 << 20)
    filters = [{"id": lzma.FILTER_LZMA2, "dict_size": 1 << 26}]
    with lzma.LZMAFile(io.BytesIO(archive_bytes), format=lzma.FORMAT_RAW, filters=filters) as decoded:
        with tarfile.open(fileobj=decoded, mode="r|") as archive:
            members = ", ".join(f"`{entry.name}`" for entry in archive)
    lines.extend([
        "", "## Native ONNX Runtime default download", "",
        f"- [ort-sys default archive]({url})",
        f"- Verified SHA-256 `{sha}`",
        f"- Archive members {members}",
    ])

    for component, repo, commit, filename, sha in SUPPLEMENTAL_TEXTS:
        notice = pinned_text(repo, commit, filename, sha, fetch)
        supplemental.append(f"| {component} | {notice} | `{sha}` |")
    return [*lines, "", *supplemental]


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


def tracked_assets():
    # A source archive beneath another checkout inherits the parent's Git tree.
    # In that case ls-tree can succeed while reporting no tracked files at all.
    checkout = Path(os.fsdecode(run("git", "rev-parse", "--show-toplevel").rstrip(b"\n")))
    if checkout.resolve() != ROOT.resolve():
        raise ValueError("run the notice audit from its own Git checkout root")
    names = run("git", "ls-tree", "-rz", "--full-tree", "--name-only", "HEAD").decode().split("\0")
    return [name for name in names if Path(name).suffix.lower() in ASSET_SUFFIXES]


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
    for name in tracked_assets():
        contents = run("git", "show", f"HEAD:{name}")
        lines.append(f"| `{name}` | `{hashlib.sha256(contents).hexdigest()}` |")
    return lines


def main():
    arguments = argparse.ArgumentParser(description=__doc__)
    arguments.add_argument("--fetch-notices", action="store_true", help="download missing or invalid pinned evidence")
    options = arguments.parse_args()
    try:
        sections = [upstream_inventory(), cargo_inventory(options.fetch_notices), resource_inventory()]
    except (OSError, ValueError, StopIteration, KeyError, lzma.LZMAError, tarfile.TarError) as error:
        print(f"Notice audit failed ({type(error).__name__}): {error}", file=sys.stderr)
        return 1
    title = "# Local third-party notice audit"
    print("\n\n".join([title, *("\n".join(lines) for lines in sections)]))
    return 0


if __name__ == "__main__":
    sys.exit(main())
