"""Submit the signed Android bundle after the matching GitHub release."""

import hashlib
import json
import os
import sys
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import Request, urlopen

APP = "androidpublisher/v3/applications/com.keyhoarder.configurator"
PUBLISHED = "RELEASE_LIFECYCLE_STATE_PUBLISHED"
PENDING = {
    "RELEASE_LIFECYCLE_STATE_NOT_SENT_FOR_REVIEW": "awaiting submission in Play Console",
    "RELEASE_LIFECYCLE_STATE_IN_REVIEW": "in review",
    "RELEASE_LIFECYCLE_STATE_QUEUED": "queued for review",
    "RELEASE_LIFECYCLE_STATE_APPROVED_NOT_PUBLISHED": "awaiting publication in Play Console",
}


def request(method, path, data=None):
    headers = {"Authorization": "Bearer " + os.environ["PLAY_TOKEN"]}
    if isinstance(data, bytes):
        headers["Content-Type"] = "application/octet-stream"
    elif data is not None:
        headers["Content-Type"] = "application/json"
        data = json.dumps(data).encode()
    url = "https://androidpublisher.googleapis.com/" + path
    req = Request(url, data, headers, method=method)
    try:
        with urlopen(req, timeout=300) as response:
            return json.loads(response.read() or b"{}")
    except HTTPError as error:
        message = json.loads(error.read())["error"]["message"]
        if error.code == 404 and method == "GET" and path.endswith("/releases") and "Package not found" in message:
            print("::notice::Play has not registered this package yet. Check the first console upload.")
            return {}
        raise RuntimeError(f"Play API {method} {path} ({error.code}): {message}") from error


def select_track(api, override, code):
    if override and override not in ("alpha", "production"):
        raise ValueError("GOOGLE_PLAY_TRACK must be alpha, production or empty")
    for track in ("production", "alpha"):
        releases = api("GET", f"{APP}/tracks/{track}/releases").get("releases", [])
        if releases and override and override != track:
            raise RuntimeError("Refusing to publish to alpha after production has started")
        if not override and track == "alpha" and releases and all(
            r.get("releaseLifecycleState") == "RELEASE_LIFECYCLE_STATE_DRAFT" for r in releases
        ):
            break
        pending = [r for r in releases if r.get("releaseLifecycleState") != PUBLISHED]
        if len(pending) == 1:
            state = PENDING.get(pending[0].get("releaseLifecycleState"))
            versions = {a.get("versionCode") for a in pending[0].get("activeArtifacts", [])}
            if state and versions == {code}:
                print(f"::notice::Play {track} version {code} is already {state}. Skipping upload.")
                return None
        if pending:
            raise RuntimeError(f"Resolve the pending {track} release in Play Console before retrying")
        if releases or override == track:
            return track
    print("::notice::No live Play release yet. Complete the first release in Play Console.")
    return None


def publish(bundle, code, override="", api=request):
    track = select_track(api, override, code)
    if not track:
        return
    edit = api("POST", f"{APP}/edits", {})["id"]
    path = f"{APP}/edits/{edit}"
    target = f"{path}/tracks/{track}"
    committed = False
    try:
        releases = api("GET", target).get("releases", [])
        if any(r["status"] != "completed" for r in releases):
            raise RuntimeError(f"Refusing to replace an unfinished rollout on {track}")
        versions = [int(v) for r in releases for v in r["versionCodes"]]
        if versions and max(versions) >= code:
            print(f"Play {track} already has version {max(versions)} or newer. Skipping {code}.")
            return
        data = bundle.read_bytes()
        uploaded = api("POST", f"upload/{path}/bundles?uploadType=media", data)
        if uploaded["versionCode"] != code or uploaded["sha256"] != hashlib.sha256(data).hexdigest():
            raise RuntimeError("The uploaded Play bundle does not match the release")
        release = {"versionCodes": [str(code)], "status": "completed"}
        api("PUT", target, {"track": track, "releases": [release]})
        api("POST", f"{path}:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW")
        committed = True
        print(f"Submitted version {code} to Google Play for review on {track}.")
    finally:
        if not committed:
            try:
                api("DELETE", path)
            except RuntimeError as error:
                print(f"::warning::Could not discard the temporary Play edit: {error}")


if __name__ == "__main__":
    publish(Path(sys.argv[1]), int(os.environ["GITHUB_RUN_NUMBER"]), os.getenv("PLAY_TRACK"))
