"""Checks a recipe's name, version and every processor's source files."""

import hashlib
import sys
import urllib.request
from pathlib import Path


def fail(message):
    sys.exit(f"Refused: {message}")


def fields(text):
    found = {}
    for line in text.splitlines():
        key, separator, value = line.strip().partition(" = ")
        if separator:
            found.setdefault(key, []).append(value)
    return found


def digest(stream):
    total = hashlib.sha256()
    while block := stream.read(1 << 20):
        total.update(block)
    return total.hexdigest()


def main(recipe, package, version, files=None):
    summary = Path(recipe) / ".SRCINFO"
    if not summary.is_file():
        fail("the recipe has no .SRCINFO, so it was not prepared")
    info = fields(summary.read_text())
    if info.get("pkgbase") != [package]:
        fail(f"the recipe is for {info.get('pkgbase')}, not {package}")
    if info.get("pkgver") != [version]:
        fail(f"the recipe is for version {info.get('pkgver')}, not {version}")
    if "x86_64" not in info.get("arch", []) and info.get("arch") != ["any"]:
        fail("the AUR takes only packages that support x86_64")
    sources = [key for key in info if key == "source" or key.startswith("source_")]
    if not sources:
        fail("the recipe has no sources")
    for key in sources:
        sums = info.get(key.replace("source", "sha256sums", 1), [])
        if len(sums) != len(info[key]):
            fail(f"{key} and its sha256sums differ in length")
        for source, expected in zip(info[key], sums):
            name, _, url = source.rpartition("::")
            if not url.startswith("https://"):
                fail(f"{url} is not an https address")
            if len(expected) != 64:
                fail(f"{url} has no sha256 checksum")
            end = url.rsplit("/", 1)[1]
            local = [Path(files) / n for n in (name, end) if n] if files else []
            local = next((path for path in local if path.is_file()), None)
            try:
                with local.open("rb") if local else urllib.request.urlopen(url, timeout=60) as stream:
                    actual = digest(stream)
            except OSError as error:
                fail(f"{url} could not be read: {error}")
            if actual != expected:
                fail(f"{local or url} does not match its checksum")
            print(f"Matches its checksum: {local or url}")


main(*sys.argv[1:])
