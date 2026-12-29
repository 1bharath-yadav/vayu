"""Deterministic unit checks for benchmark metadata and optional grounding metrics."""

from __future__ import annotations

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))

from bench import _bench, _safe_meta, grounding_metrics
from compare import _attempted, _payload_counts, _success_rate, _successful


class BenchmarkMetadataTests(unittest.TestCase):
    def test_attempts_include_failed_runs_and_keep_per_run_metadata(self) -> None:
        calls = 0

        def fake_run() -> tuple[bool, dict[str, object]]:
            nonlocal calls
            calls += 1
            if calls == 2:
                return False, {"error": "offline", "provider": "ax-test"}
            return True, {"provider": "ax-test", "count": 3}

        result = _bench("observe.test", 3, fake_run, warmup=0)
        self.assertEqual(result["attempted_count"], 3)
        self.assertEqual(result["successful_count"], 2)
        self.assertEqual(result["sample_count"], 2)
        self.assertAlmostEqual(result["success_rate"], 2 / 3, places=4)
        self.assertEqual(len(result["run_metadata"]), 3)
        self.assertEqual(result["run_metadata"][1]["meta"]["error"], "offline")
        self.assertEqual(result["meta_stable"]["provider"], "ax-test")

    def test_report_metadata_redacts_credentials(self) -> None:
        safe = _safe_meta({"provider": "test", "auth_token": "never-write-this", "nested": {"api_key": "x"}})
        self.assertEqual(safe["auth_token"], "<redacted>")
        self.assertEqual(safe["nested"]["api_key"], "<redacted>")

    def test_compare_reads_attempt_and_payload_counts(self) -> None:
        item = {
            "attempted_count": 4,
            "successful_count": 3,
            "success_rate": 0.75,
            "run_metadata": [{"meta": {"count": 12}}, {"meta": {"count": 12}}],
        }
        self.assertEqual(_attempted(item), 4)
        self.assertEqual(_successful(item), 3)
        self.assertEqual(_success_rate(item), 0.75)
        self.assertEqual(_payload_counts(item), {12})


class GroundingMetricTests(unittest.TestCase):
    def test_one_to_one_precision_recall_and_iou(self) -> None:
        metrics = grounding_metrics(
            [{
                "ground_truth_boxes": [[0, 0, 10, 10], [20, 20, 30, 30]],
                "predicted_boxes": [[0, 0, 10, 10], [20, 20, 29, 29], [40, 40, 50, 50]],
            }],
            iou_threshold=0.5,
        )
        self.assertEqual(metrics["matches"], 2)
        self.assertEqual(metrics["precision"], 0.6667)
        self.assertEqual(metrics["recall"], 1.0)
        self.assertEqual(metrics["mean_matched_iou"], 0.905)

    def test_duplicate_predictions_cannot_match_one_truth_twice(self) -> None:
        metrics = grounding_metrics(
            [{"ground_truth_boxes": [[0, 0, 10, 10]], "predicted_boxes": [[0, 0, 10, 10], [0, 0, 10, 10]]}]
        )
        self.assertEqual(metrics["matches"], 1)
        self.assertEqual(metrics["precision"], 0.5)
        self.assertEqual(metrics["recall"], 1.0)

    def test_ambiguous_overlap_uses_maximum_cardinality_matching(self) -> None:
        metrics = grounding_metrics(
            [{
                "ground_truth_boxes": [[0, 0, 10, 10], [8, 0, 18, 10]],
                "predicted_boxes": [[3, 0, 13, 10], [0, 0, 10, 10]],
            }],
            iou_threshold=0.3,
        )
        self.assertEqual(metrics["matches"], 2)
        self.assertEqual(metrics["precision"], 1.0)
        self.assertEqual(metrics["recall"], 1.0)


if __name__ == "__main__":
    unittest.main()
