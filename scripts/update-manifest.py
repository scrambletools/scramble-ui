#!/usr/bin/env python3
"""Writes and signs a release's update manifest; see docs/UPDATES.md.

  update-manifest.py keygen KEY
      Makes an Ed25519 key at KEY and prints its public key in hex, for
      the app's source. Keep KEY offline and in the release secrets.
  update-manifest.py public KEY
      Prints KEY's public key in hex.
  update-manifest.py write --app NAME --version X.Y.Z --tag TAG --key KEY [--notes URL] DIR [TARGET=FILE[,FILE...]...]
      Writes DIR/update.json, listing each target's files from DIR with
      their sizes and SHA-256, and its signature, DIR/update.json.sig.
      X.Y will do for X.Y.0. An app that isn't released on GitHub gives
      the page with the release's notes, if it has one, as URL.

Targets are SYSTEM-PROCESSOR-KIND[-FLAVOR], such as linux-x86_64-tarball,
linux-aarch64-deb-ubuntu24.04 or macos-aarch64-pkg, with the processor
named as Rust names it (x86_64, aarch64, riscv64). An Arch package's kind
is pacman, such as linux-riscv64-pacman, with .pkg.tar.zst or .pkg.tar.xz
files and no flavor. Android's targets are android-PROCESSOR-apk, with
aarch64, arm, x86_64 or x86; list an .apk for every processor under each.
Apps only tell of an Android release, so its list can also have no files,
with --no-files in place of the targets. List the app's own package first, then its helpers.
Signing uses the openssl command, 3.0 or later.
"""

import argparse
import hashlib
import json
import os
import re
import subprocess
import sys
import tempfile

SYSTEMS = ("linux", "windows", "macos", "android")
PROCESSORS = ("x86_64", "aarch64", "riscv64")
ANDROID_PROCESSORS = ("aarch64", "arm", "x86_64", "x86")
KINDS = ("msi", "msix", "zip", "dmg", "pkg", "appimage", "tarball", "deb", "rpm", "pacman", "apk")
ONLY = {"msix": "windows", "pacman": "linux", "apk": "android"}
ENDINGS = {"msix": (".msix", ".msixbundle"), "pacman": (".pkg.tar.zst", ".pkg.tar.xz"), "apk": (".apk",)}


def openssl(*args, data=None):
    return subprocess.run(["openssl", *args], input=data, capture_output=True, check=True).stdout


def public_hex(key):
    der = openssl("pkey", "-in", key, "-pubout", "-outform", "DER")
    return der[-32:].hex()


def keygen(key):
    if os.path.exists(key):
        sys.exit(f"{key} exists already")
    old = os.umask(0o077)
    try:
        openssl("genpkey", "-algorithm", "ed25519", "-out", key)
    finally:
        os.umask(old)
    print(public_hex(key))


def check_target(name):
    parts = name.split("-", 3)
    if len(parts) < 3 or parts[0] not in SYSTEMS or parts[2] not in KINDS:
        sys.exit(f"not a target: {name}")
    if parts[1] not in (ANDROID_PROCESSORS if parts[0] == "android" else PROCESSORS):
        sys.exit(f"not a target: {name}")
    if parts[2] in ONLY and (len(parts) == 4 or parts[0] != ONLY[parts[2]]):
        sys.exit(f"not a target: {name}")
    if parts[0] == "android" and parts[2] != "apk":
        sys.exit(f"not a target: {name}")
    if len(parts) == 4 and not re.fullmatch(r"[A-Za-z0-9.]+", parts[3]):
        sys.exit(f"not a flavor: {parts[3]}")
    return parts[2]


def describe(folder, name):
    if re.search(r"[/\\:]", name) or name.startswith("."):
        sys.exit(f"not a plain file name: {name}")
    path = os.path.join(folder, name)
    digest = hashlib.sha256()
    with open(path, "rb") as file:
        for chunk in iter(lambda: file.read(1 << 20), b""):
            digest.update(chunk)
    return {"name": name, "size": os.path.getsize(path), "sha256": digest.hexdigest()}


def write(args):
    targets = {}
    if not args.targets and not args.no_files:
        sys.exit("no targets; give --no-files for a release the app only tells of")
    if args.targets and args.no_files:
        sys.exit("--no-files with targets")
    for pair in args.targets:
        name, _, files = pair.partition("=")
        kind = check_target(name)
        if name in targets or not files:
            sys.exit(f"target given twice or without files: {name}")
        files = files.split(",")
        for file in files:
            if not file.endswith(ENDINGS.get(kind, "")):
                sys.exit(f"not a {kind} file: {file}")
        targets[name] = [describe(args.folder, file) for file in files]
    if not re.fullmatch(r"(0|[1-9]\d*)(\.(0|[1-9]\d*)){1,2}([-+][0-9A-Za-z.-]+)?", args.version):
        sys.exit(f"not a version: {args.version}")
    manifest = {"app": args.app, "version": args.version, "tag": args.tag, "targets": targets}
    if args.notes:
        if not args.notes.startswith("https://"):
            sys.exit(f"not an https address: {args.notes}")
        manifest["notes"] = args.notes
    data = (json.dumps(manifest, indent=1) + "\n").encode()
    with tempfile.TemporaryDirectory() as scratch:
        unsigned = os.path.join(scratch, "update.json")
        with open(unsigned, "wb") as file:
            file.write(data)
        signature = openssl("pkeyutl", "-sign", "-inkey", args.key, "-rawin", "-in", unsigned)
        raw = os.path.join(scratch, "update.json.sig")
        with open(raw, "wb") as file:
            file.write(signature)
        openssl("pkeyutl", "-verify", "-inkey", args.key, "-rawin", "-in", unsigned, "-sigfile", raw)
    with open(os.path.join(args.folder, "update.json"), "wb") as file:
        file.write(data)
    with open(os.path.join(args.folder, "update.json.sig"), "w") as file:
        file.write(signature.hex() + "\n")
    print(f"update.json: {args.app} {args.version}, {len(targets)} targets, key {public_hex(args.key)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("keygen").add_argument("key")
    commands.add_parser("public").add_argument("key")
    writer = commands.add_parser("write")
    writer.add_argument("--app", required=True)
    writer.add_argument("--version", required=True)
    writer.add_argument("--tag", required=True)
    writer.add_argument("--key", required=True)
    writer.add_argument("--notes")
    writer.add_argument("--no-files", action="store_true")
    writer.add_argument("folder")
    writer.add_argument("targets", nargs="*")
    args = parser.parse_args()
    if args.command == "keygen":
        keygen(args.key)
    elif args.command == "public":
        print(public_hex(args.key))
    else:
        write(args)


if __name__ == "__main__":
    main()
