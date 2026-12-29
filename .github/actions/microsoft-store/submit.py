#!/usr/bin/env python3
import json
import os
import re
import sys
import time
import urllib.error
import urllib.request

API = os.environ.get("STORE_API", "https://api.store.microsoft.com")
POLL = float(os.environ.get("STORE_POLL", "20"))
LIMIT = 45 * 60
PROCESSORS = {"x64": "X64", "arm64": "Arm64", "x86": "X86"}


def parse(text):
    urls = {}
    for line in filter(None, map(str.strip, text.splitlines())):
        match = re.fullmatch(r"(https://[^|\s]+)\|(\w+)", line)
        if not match or match[2] not in PROCESSORS or match[2] in urls:
            sys.exit(f"{line} is not an address and a processor of its own")
        urls[match[2]] = match[1]
    return urls or sys.exit("no installers")


def updated(packages, urls):
    if not packages:
        sys.exit("the product has no packages; make its first submission in Partner Center")
    result, left = [], dict(urls)
    for package in packages:
        names = [name.lower() for name in package.get("architectures") or []]
        if len(names) != 1 or names[0] not in left:
            sys.exit(f"the Store has a package for {names}, which this release does not")
        result.append({**package, "packageUrl": left.pop(names[0])})
    for name, url in left.items():
        result.append({**packages[0], "architectures": [PROCESSORS[name]], "packageUrl": url})
    return [{key: value for key, value in package.items() if key != "packageId"} for package in result]


class Store:
    def __init__(self, product, seller, token):
        self.base = f"{API}/submission/v1/product/{product}/"
        self.headers = {
            "Authorization": f"Bearer {token}",
            "X-Seller-Account-Id": seller,
            "Content-Type": "application/json",
        }

    def call(self, method, path, body=None):
        data = json.dumps(body).encode() if body is not None else b"" if method == "POST" else None
        for attempt in range(5):
            request = urllib.request.Request(self.base + path, data, self.headers, method=method)
            try:
                with urllib.request.urlopen(request, timeout=120) as response:
                    return json.load(response)
            except urllib.error.HTTPError as error:
                # Only a refusal for the rate is safe to repeat.
                if error.code == 429 and attempt < 4:
                    time.sleep(int(error.headers.get("Retry-After") or 30))
                    continue
                sys.exit(f"{method} {path}: HTTP {error.code}: {error.read().decode(errors='replace')[:2000]}")

    def ask(self, method, path, body=None):
        answer = self.call(method, path, body)
        if not answer.get("isSuccess"):
            sys.exit(f"{method} {path}: {json.dumps(answer.get('errors'))}")
        return answer.get("responseData") or {}

    def wait_until_ready(self):
        end = time.monotonic() + LIMIT
        while True:
            answer = self.call("GET", "status")
            errors = answer.get("errors") or []
            # While it takes the packages in, it lists them as errors too.
            fatal = [e for e in errors if e.get("target") != "packages" or e.get("code") == "packageuploaderror"]
            if fatal or not answer.get("isSuccess"):
                sys.exit(f"the Store refused the packages: {json.dumps(errors)}")
            if (answer.get("responseData") or {}).get("isReady"):
                return
            if time.monotonic() > end:
                sys.exit(f"the Store was not ready in time: {json.dumps(errors)}")
            time.sleep(POLL)


def main():
    urls = parse(os.environ["URLS"])
    store = Store(os.environ["PRODUCT"], os.environ["SELLER"], os.environ["STORE_TOKEN"])
    ongoing = store.ask("GET", "status").get("ongoingSubmissionId")
    packages = store.ask("GET", "packages").get("packages") or []
    wanted = updated(packages, urls)
    print("The Store has:", *(package.get("packageUrl") for package in packages), sep="\n  ")
    print("This release has:", *(package["packageUrl"] for package in wanted), sep="\n  ")
    if ongoing:
        sys.exit(f"submission {ongoing} is still being certified; run this again once it is through")
    if os.environ.get("SUBMIT") != "true":
        print("Nothing sent")
        return
    store.ask("PUT", "packages", {"packages": wanted})
    store.ask("POST", "packages/commit")
    store.wait_until_ready()
    submission = store.ask("POST", "submit").get("submissionId")
    if not submission:
        sys.exit("the Store gave no submission number; look in Partner Center")
    print(f"Submitted as {submission}; certification can take days")


if __name__ == "__main__":
    main()
