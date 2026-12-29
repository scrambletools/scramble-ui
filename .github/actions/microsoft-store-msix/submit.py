#!/usr/bin/env python3
import json
import os
import pathlib
import re
import sys
import tempfile
import time
import urllib.error
import urllib.request
import zipfile

API = os.environ.get("STORE_API", "https://manage.devcenter.microsoft.com")
POLL = float(os.environ.get("STORE_POLL", "60"))
LIMIT = 40 * 60
KINDS = {".msix", ".msixbundle", ".msixupload", ".appx", ".appxbundle", ".appxupload"}
TIER = r"Tier[0-9]+"
MODES = {"MANUAL": "Manual", "IMMEDIATE": "Immediate"}


class Refused(Exception):
    pass


def parse(text):
    paths = [pathlib.Path(line) for line in filter(None, map(str.strip, text.splitlines()))]
    for path in paths:
        if path.suffix.lower() not in KINDS or not path.is_file():
            sys.exit(f"{path} is not an MSIX package")
    if not paths or len({path.name for path in paths}) != len(paths):
        sys.exit("the packages need names of their own, and there must be one")
    return paths


def updated(submission, names, notes, mode, price):
    old = submission.get("applicationPackages") or []
    if {package["fileName"] for package in old} & set(names):
        raise Refused("the Store already has a package of that name; put the version in it")
    packages = [{**package, "fileStatus": "PendingDelete"} for package in old]
    packages += [
        {
            "fileName": name,
            "fileStatus": "PendingUpload",
            "minimumDirectXVersion": "None",
            "minimumSystemRam": "None",
        }
        for name in names
    ]
    result = {**submission, "applicationPackages": packages, "targetPublishMode": mode}
    # An update replaces everything, so the price has to be stated.
    result["pricing"] = {**(submission.get("pricing") or {}), "priceId": price}
    if notes:
        listings = json.loads(json.dumps(submission.get("listings") or {}))
        for listing in listings.values():
            if listing.get("baseListing"):
                listing["baseListing"]["releaseNotes"] = notes
        result["listings"] = listings
    return result


class Store:
    def __init__(self, app, token):
        self.base = f"{API}/v1.0/my/applications/{app}"
        self.headers = {"Authorization": f"Bearer {token}", "Content-Type": "application/json"}

    def call(self, method, path="", body=None):
        data = json.dumps(body).encode() if body is not None else b"" if method == "POST" else None
        for attempt in range(5):
            request = urllib.request.Request(self.base + path, data, self.headers, method=method)
            try:
                with urllib.request.urlopen(request, timeout=300) as response:
                    return json.loads(response.read() or b"{}")
            except urllib.error.HTTPError as error:
                # Only a refusal for the rate is safe to repeat.
                if error.code == 429 and attempt < 4:
                    time.sleep(int(error.headers.get("Retry-After") or 30))
                    continue
                raise Refused(f"{method} {path or 'app'}: HTTP {error.code}: {error.read().decode(errors='replace')[:2000]}")


def upload(address, paths):
    with tempfile.TemporaryDirectory() as folder:
        archive = pathlib.Path(folder, "packages.zip")
        with zipfile.ZipFile(archive, "w", zipfile.ZIP_STORED) as out:
            for path in paths:
                out.write(path, path.name)
        with archive.open("rb") as data:
            headers = {
                "x-ms-blob-type": "BlockBlob",
                "Content-Type": "application/zip",
                "Content-Length": str(archive.stat().st_size),
            }
            # Some signatures in these addresses hold a bare plus sign.
            request = urllib.request.Request(address.replace("+", "%2B"), data, headers, method="PUT")
            try:
                urllib.request.urlopen(request, timeout=1800).close()
            except urllib.error.HTTPError as error:
                raise Refused(f"uploading the packages: HTTP {error.code}")


def main():
    paths = parse(os.environ["PACKAGES"])
    mode = MODES.get(os.environ.get("RELEASE") or "MANUAL") or sys.exit("RELEASE is MANUAL or IMMEDIATE")
    store = Store(os.environ["APP"], os.environ["STORE_TOKEN"])
    app = store.call("GET")
    last = (app.get("lastPublishedApplicationSubmission") or {}).get("id")
    if not last:
        sys.exit("the app has no published submission; make its first one in Partner Center")
    published = store.call("GET", f"/submissions/{last}")
    price = (published.get("pricing") or {}).get("priceId")
    stated = os.environ.get("PRICE", "").strip()
    if stated and not re.fullmatch(TIER, stated):
        sys.exit(f"{stated} is not a price tier, such as Tier1012")
    if price == "Free":
        if os.environ.get("FREE") != "true":
            sys.exit("the listing is free; set its price in Partner Center, or say free: true")
        if stated:
            sys.exit(f"the listing is free, not {stated}")
    elif re.fullmatch(TIER, str(price)):
        if stated and stated != price:
            sys.exit(f"the listing's price is {price}, not {stated}")
    elif stated:
        price = stated
    else:
        sys.exit(f"the API gives the price as {price}, not its tier; state the tier as price")
    print(f"The Store has, at price {price}:")
    print(*(f"  {p['fileName']}" for p in published.get("applicationPackages") or []), sep="\n")
    print("This release has:", *(path.name for path in paths), sep="\n  ")
    pending = (app.get("pendingApplicationSubmission") or {}).get("id")
    if pending:
        sys.exit(f"submission {pending} is not published yet; publish or delete it in Partner Center first")
    if os.environ.get("SUBMIT") != "true":
        print("Nothing sent")
        return

    made = store.call("POST", "/submissions")
    at = f"/submissions/{made['id']}"
    try:
        wanted = updated(made, [path.name for path in paths], os.environ.get("NOTES", "").strip(), mode, price)
        kept = store.call("PUT", at, wanted)
        if kept.get("targetPublishMode") != mode:
            raise Refused(f"the Store would publish it {kept.get('targetPublishMode')}, not {mode}")
        if (kept.get("pricing") or {}).get("priceId") != price:
            raise Refused(f"the price would change from {price}")
        upload(made["fileUploadUrl"], paths)
    except BaseException:
        store.call("DELETE", at)
        raise
    store.call("POST", at + "/commit")
    end = time.monotonic() + LIMIT
    while True:
        answer = store.call("GET", at + "/status")
        status, details = answer.get("status"), answer.get("statusDetails") or {}
        if status not in ("PendingCommit", "CommitStarted"):
            break
        if time.monotonic() > end:
            sys.exit(f"submission {made['id']} is still {status}; look in Partner Center")
        time.sleep(POLL)
    for warning in details.get("warnings") or []:
        print(f"::warning::{warning.get('code')}: {warning.get('details')}")
    if details.get("errors") or str(status).endswith("Failed") or status == "Canceled":
        sys.exit(f"submission {made['id']} is {status}: {json.dumps(details.get('errors'))}")
    print(f"Submitted as {made['id']}, now {status}; certification can take days")
    if mode == "Manual":
        print("Once certified it waits for Publish now in Partner Center")


if __name__ == "__main__":
    try:
        main()
    except Refused as error:
        sys.exit(str(error))
