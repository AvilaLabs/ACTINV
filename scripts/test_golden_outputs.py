import contextlib
import io
import json
from pathlib import Path
import sys
import tempfile
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import golden_outputs as golden


class NormalizeTests(unittest.TestCase):
    def test_json_drops_timings_and_scratch_paths_but_keeps_results(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "result.json"
            path.write_text(json.dumps({
                "ms": 812.5,
                "steps": [{"wall_time_s": 1.2, "activity_Bq_per_g": 1.5e3}],
                "output": f"{scratch}/mesh.ndjson",
            }))
            normalized = json.loads(golden.normalize_file(path, scratch))
        self.assertEqual(normalized, {
            "steps": [{"activity_Bq_per_g": 1.5e3}],
            "output": "<WORK>/mesh.ndjson",
        })

    def test_volatile_pointer_drops_only_that_field(self):
        value = {"dose_rates": {"runs": [{"sha256": "aa", "location": "pipe"}]},
                 "library": {"sha256": "bb"}}
        self.assertEqual(golden.scrub(value, "/nowhere"), {
            "dose_rates": {"runs": [{"location": "pipe"}]},
            "library": {"sha256": "bb"},
        })

    def test_json_keys_are_sorted_so_key_order_is_not_a_difference(self):
        with tempfile.TemporaryDirectory() as scratch:
            first, second = Path(scratch) / "a.json", Path(scratch) / "b.json"
            first.write_text('{"b": 1, "a": 2}')
            second.write_text('{"a": 2, "b": 1}')
            self.assertEqual(golden.normalize_file(first, scratch),
                             golden.normalize_file(second, scratch))

    def test_ndjson_is_normalized_line_by_line(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "mesh.ndjson"
            path.write_text('{"cell": 1, "cells_per_s": 3.0}\n{"cell": 2, "ms": 4}\n')
            self.assertEqual(golden.normalize_file(path, scratch), b'{"cell": 1}\n{"cell": 2}\n')

    def test_text_masks_timings_and_hashes_of_timed_inputs(self):
        text = "solved in 1182.9 ms\ninput_sha256=" + "ab" * 32 + "\nCo60 1.5e3\n"
        self.assertEqual(golden.normalize_text(text, "/nowhere"),
                         "solved in <time>\n<volatile>\nCo60 1.5e3\n")

    def test_binary_files_are_kept_as_they_are(self):
        with tempfile.TemporaryDirectory() as scratch:
            path = Path(scratch) / "table.npz"
            path.write_bytes(b"\x93\xff\x00")
            self.assertEqual(golden.normalize_file(path, scratch), b"\x93\xff\x00")


class DriftTests(unittest.TestCase):
    def test_identical_values_have_no_drift(self):
        self.assertEqual(golden.numeric_drift({"a": [1.0, 2]}, {"a": [1.0, 2]}), ([], 0.0))

    def test_reports_pointer_and_relative_change_of_a_number(self):
        paths, worst = golden.numeric_drift({"a": [1.0, 4.0]}, {"a": [1.0, 5.0]})
        self.assertEqual(paths, ["/a/1: 4.0 -> 5.0"])
        self.assertAlmostEqual(worst, 0.2)

    def test_last_digit_drift_is_tiny_but_still_reported(self):
        paths, worst = golden.numeric_drift(1.2401692745982674e-25, 1.2401692745982676e-25)
        self.assertEqual(len(paths), 1)
        self.assertLess(worst, 1e-15)

    def test_missing_key_and_length_change_are_structural(self):
        paths, worst = golden.numeric_drift({"a": 1}, {"b": 1})
        self.assertEqual(paths, ["/a (only in baseline)", "/b (only in new)"])
        self.assertEqual(worst, float("inf"))
        self.assertEqual(golden.numeric_drift([1], [1, 2])[1], float("inf"))
        self.assertEqual(golden.numeric_drift("Co60", "Co60m1")[1], float("inf"))


class CompareTests(unittest.TestCase):
    def test_counts_only_cases_whose_outputs_changed(self):
        baseline = {
            "same": {"files": {"r.json": "x"}},
            "moved": {"files": {"r.json": "x"}},
            "broken-both": {"error": "exit 1: no data"},
        }
        current = {
            "same": {"files": {"r.json": "x"}},
            "moved": {"files": {"r.json": "y"}},
            "broken-both": {"error": "exit 1: no data"},
        }
        with tempfile.TemporaryDirectory() as scratch:
            for store, value in (("old", 1.0), ("new", 2.0)):
                target = Path(scratch) / store / "moved" / "r.json"
                target.parent.mkdir(parents=True)
                target.write_text(json.dumps({"v": value}))
            with contextlib.redirect_stdout(io.StringIO()) as report:
                differences = golden.compare(baseline, current, Path(scratch) / "old",
                                             Path(scratch) / "new")
        self.assertEqual(differences, 1)
        self.assertIn("/v: 1.0 -> 2.0", report.getvalue())

    def test_a_case_that_starts_failing_is_a_difference(self):
        baseline = {"case": {"files": {"r.json": "x"}}}
        current = {"case": {"error": "exit 2: bad input"}}
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(golden.compare(baseline, current, Path("."), Path(".")), 1)


class CorpusTests(unittest.TestCase):
    def test_case_names_are_unique_and_dependencies_come_first(self):
        seen: set[str] = set()
        for item in golden.CORPUS:
            self.assertNotIn(item.name, seen)
            for need in item.needs:
                self.assertIn(need, seen, f"{item.name} needs {need}, which runs later")
            seen.add(item.name)

    def test_every_repository_input_exists(self):
        root = golden.ROOT
        for item in golden.CORPUS:
            for argument in item.argv:
                for token in argument.removeprefix("sh:").split():
                    if token.startswith("examples/") and not item.setup:
                        self.assertTrue((root / token).exists(), f"{item.name}: {token}")
            for source, _ in item.setup:
                if "{work}" not in source:
                    self.assertTrue((root / source).exists(), f"{item.name}: {source}")


if __name__ == "__main__":
    unittest.main()
