import hashlib
import unittest
from unittest.mock import Mock, call

from publish import APP, PUBLISHED, publish, select_track

LIVE = {"releases": [{"releaseLifecycleState": PUBLISHED}]}
BUNDLE = b"app bundle"
UPLOAD = {"versionCode": 76, "sha256": hashlib.sha256(BUNDLE).hexdigest()}
EDIT = f"{APP}/edits/123"
ALPHA = f"{EDIT}/tracks/alpha"


class PlayReleaseTests(unittest.TestCase):
    def test_first_release_waits_for_console(self):
        api = Mock(return_value={})
        publish(None, 76, api=api)
        self.assertEqual(api.call_args_list, [
            call("GET", f"{APP}/tracks/production/releases"),
            call("GET", f"{APP}/tracks/alpha/releases"),
        ])

    def test_first_draft_stays_in_console(self):
        draft = {"releases": [{"releaseLifecycleState": "RELEASE_LIFECYCLE_STATE_DRAFT"}]}
        api = Mock(side_effect=[{}, draft])
        publish(None, 76, api=api)
        self.assertEqual(api.call_count, 2)

    def test_production_takes_priority(self):
        self.assertEqual(select_track(Mock(return_value=LIVE), "", 76), "production")
        self.assertEqual(select_track(Mock(return_value={}), "production", 76), "production")
        for invalid in ("alpha", "beta"):
            with self.assertRaises((ValueError, RuntimeError)):
                select_track(Mock(return_value=LIVE), invalid, 76)

    def test_same_version_in_play_console_does_not_open_an_edit(self):
        for state in ("NOT_SENT_FOR_REVIEW", "IN_REVIEW", "QUEUED", "APPROVED_NOT_PUBLISHED"):
            with self.subTest(state=state):
                release = {
                    "releaseLifecycleState": f"RELEASE_LIFECYCLE_STATE_{state}",
                    "activeArtifacts": [{"versionCode": 76}],
                }
                api = Mock(side_effect=[{}, {"releases": [release]}])
                publish(None, 76, api=api)
                self.assertEqual(api.call_count, 2)
                api = Mock(return_value={"releases": [*LIVE["releases"], release]})
                publish(None, 76, api=api)
                api.assert_called_once_with("GET", f"{APP}/tracks/production/releases")

    def test_conflicting_or_rejected_release_stops_before_edit(self):
        for state, versions in (("IN_REVIEW", []), ("IN_REVIEW", [75]), ("IN_REVIEW", [75, 76]), ("NOT_APPROVED", [76])):
            with self.subTest(state=state, versions=versions):
                release = {
                    "releaseLifecycleState": f"RELEASE_LIFECYCLE_STATE_{state}",
                    "activeArtifacts": [{"versionCode": v} for v in versions],
                }
                api = Mock(return_value={"releases": [release]})
                with self.assertRaisesRegex(RuntimeError, "pending"):
                    publish(None, 76, api=api)
                api.assert_called_once()

    def test_closed_test_is_submitted_for_review(self):
        api = Mock(side_effect=[{}, LIVE, {"id": "123"}, {}, UPLOAD, {}, {}])
        publish(Mock(**{"read_bytes.return_value": BUNDLE}), 76, api=api)
        self.assertEqual(api.call_args_list[-3:], [
            call("POST", f"upload/{EDIT}/bundles?uploadType=media", BUNDLE),
            call("PUT", ALPHA, {"track": "alpha", "releases": [{"versionCodes": ["76"], "status": "completed"}]}),
            call("POST", f"{EDIT}:commit?changesInReviewBehavior=ERROR_IF_IN_REVIEW"),
        ])

    def test_retries_and_staged_rollouts_do_not_upload(self):
        for status in ("completed", "inProgress", "halted", "draft"):
            track = {"releases": [{"status": status, "versionCodes": ["76"]}]}
            api = Mock(side_effect=[{}, LIVE, {"id": "123"}, track, {}])
            if status == "completed":
                publish(None, 76, api=api)
            else:
                with self.assertRaisesRegex(RuntimeError, "unfinished"):
                    publish(None, 76, api=api)
            api.assert_called_with("DELETE", EDIT)

    def test_wrong_version_or_digest_discards_edit(self):
        for upload in (dict(UPLOAD, versionCode=75), dict(UPLOAD, sha256="wrong")):
            api = Mock(side_effect=[{}, LIVE, {"id": "123"}, {}, upload, {}])
            with self.assertRaisesRegex(RuntimeError, "does not match"):
                publish(Mock(**{"read_bytes.return_value": BUNDLE}), 76, api=api)
            api.assert_called_with("DELETE", EDIT)
