#!/usr/bin/env python3
import base64
import calendar
import hashlib
import hmac
import json
import os
import re
import struct
import sys
import time
import urllib.error
import urllib.request

API = os.environ.get("GITHUB_API_URL", "https://api.github.com")
STEP = 30
EARLIER = 4
LATER = 1
SHORTEST_KEY = 32
MOST_REFUSED = 5


def secret(key):
    key = re.sub(r"[\s-]", "", key).upper()
    if len(key) < SHORTEST_KEY or not re.fullmatch(r"[A-Z2-7]+", key):
        sys.exit("Refused: the approval key is not set, or is not 32 or more of A to Z and 2 to 7.")
    return base64.b32decode(key + "=" * (-len(key) % 8))


def code_at(key, step):
    digest = hmac.new(key, struct.pack(">Q", step), hashlib.sha1).digest()
    start = digest[-1] & 15
    return f"{(struct.unpack('>I', digest[start:start + 4])[0] & 0x7FFFFFFF) % 1_000_000:06d}"


def matching_step(key, code, moment):
    now = int(moment) // STEP
    found = None
    for step in range(now - EARLIER, now + LATER + 1):
        if hmac.compare_digest(code_at(key, step), code):
            found = step
    return found


def call(method, path, token, body=None):
    request = urllib.request.Request(
        f"{API}/repos/{path}",
        data=None if body is None else json.dumps(body).encode(),
        headers={"Authorization": f"Bearer {token}", "Accept": "application/vnd.github+json"},
        method=method,
    )
    with urllib.request.urlopen(request, timeout=60) as response:
        return json.load(response)


def started(run):
    return calendar.timegm(time.strptime(run["created_at"], "%Y-%m-%dT%H:%M:%SZ"))


def too_many_refused(repository, token, run):
    since = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(started(run) - 3600))
    path = f"{repository}/actions/workflows/{run['workflow_id']}/runs"
    found = call("GET", f"{path}?status=failure&created=%3E%3D{since}&per_page=1", token)
    return found["total_count"] >= MOST_REFUSED


def use_up(repository, token, step, commit):
    try:
        call("POST", f"{repository}/git/refs", token, {"ref": f"refs/tags/approval/{step}", "sha": commit})
    except urllib.error.HTTPError as error:
        detail = error.read().decode(errors="replace")
        if error.code == 422 and "already exists" in detail:
            sys.exit("Refused: that code was used already. Wait for the next one.")
        sys.exit(f"Refused: the code could not be marked as used (HTTP {error.code}).")


def checked_build(repository, token, number, workflow, branch):
    if not number.isdigit():
        sys.exit("Refused: name the build by its run number, the last part of its address.")
    run = call("GET", f"{repository}/actions/runs/{number}", token)
    if run["path"].split("@")[0] != f".github/workflows/{workflow}":
        sys.exit(f"Refused: run {number} is not a run of {workflow}.")
    if run["head_branch"] != branch or run["event"] == "pull_request":
        sys.exit(f"Refused: run {number} was not built from {branch}.")
    if run["conclusion"] != "success":
        sys.exit(f"Refused: run {number} did not succeed.")
    return run


def main():
    env = os.environ
    with open(env["GITHUB_EVENT_PATH"], encoding="utf-8") as file:
        event = json.load(file)
    if env["GITHUB_EVENT_NAME"] != "workflow_dispatch":
        sys.exit("Refused: a release is approved only in a run started by hand.")
    if env["GITHUB_REF"] != f"refs/heads/{event['repository']['default_branch']}":
        sys.exit("Refused: start the run from the default branch.")
    code = re.sub(r"\s", "", str((event.get("inputs") or {}).get(env["CODE_INPUT"]) or ""))
    if not re.fullmatch(r"[0-9]{6}", code):
        sys.exit("Refused: enter the six digits from the authenticator app.")
    print(f"::add-mask::{code}")
    key = secret(env.get("APPROVAL_KEY", ""))
    here, token = env["GITHUB_REPOSITORY"], env["GITHUB_TOKEN"]
    build = checked_build(
        env.get("BUILD_REPOSITORY") or here,
        env.get("BUILD_TOKEN") or token,
        env["BUILD_RUN"].strip(),
        env["BUILD_WORKFLOW"],
        env["BUILD_BRANCH"],
    )
    this = call("GET", f"{here}/actions/runs/{env['GITHUB_RUN_ID']}", token)
    if too_many_refused(here, token, this):
        sys.exit(f"Refused: {MOST_REFUSED} runs failed within the hour. Wait before trying again.")
    step = matching_step(key, code, started(this))
    if step is None:
        sys.exit("Refused: that was not the current code when the run was started.")
    use_up(here, token, step, env["GITHUB_SHA"])
    what = f"{build['repository']['full_name']} run {build['id']}, commit {build['head_sha']}"
    print(f"Approved: {what}")
    with open(env["GITHUB_STEP_SUMMARY"], "a", encoding="utf-8") as file:
        file.write(f"Approved: {what}\n")
    with open(env["GITHUB_OUTPUT"], "a", encoding="utf-8") as file:
        file.write(f"commit={build['head_sha']}\n")


if __name__ == "__main__":
    try:
        main()
    except (urllib.error.URLError, KeyError) as error:
        sys.exit(f"Refused: {type(error).__name__}: {error}")
