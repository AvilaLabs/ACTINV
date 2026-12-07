import json
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import perf_gate as gate

ROOT = Path(__file__).resolve().parents[1]


class JudgeTests(unittest.TestCase):
    def test_noise_inside_the_limits_passes(self):
        verdict = gate.judge("c", gate.Sample(10.0, 700.0), gate.Sample(11.0, 720.0))
        self.assertFalse(verdict.failed)

    def test_slower_by_more_than_the_ratio_and_the_slack_fails(self):
        verdict = gate.judge("c", gate.Sample(10.0, 700.0), gate.Sample(12.0, 700.0))
        self.assertTrue(verdict.slower)
        self.assertFalse(verdict.larger)

    def test_a_short_case_needs_the_absolute_slack_too(self):
        # Twice as slow, but only half a second: startup noise, not a regression.
        self.assertFalse(gate.judge("c", gate.Sample(0.5, 50.0), gate.Sample(1.0, 50.0)).slower)

    def test_more_memory_fails(self):
        verdict = gate.judge("c", gate.Sample(10.0, 700.0), gate.Sample(10.0, 800.0))
        self.assertTrue(verdict.larger)
        self.assertFalse(verdict.slower)

    def test_small_memory_growth_on_a_small_case_passes(self):
        self.assertFalse(gate.judge("c", gate.Sample(1.0, 100.0), gate.Sample(1.0, 120.0)).larger)

    def test_faster_and_smaller_passes(self):
        self.assertFalse(gate.judge("c", gate.Sample(58.0, 1600.0), gate.Sample(42.0, 740.0)).failed)

    def test_best_keeps_the_smallest_of_each(self):
        self.assertEqual(gate.best([gate.Sample(3.0, 10.0), gate.Sample(2.0, 12.0)]),
                         gate.Sample(2.0, 10.0))


class CaseTests(unittest.TestCase):
    def test_every_case_input_exists_and_parses(self):
        for case in gate.CASES:
            inputs = [arg for arg in case.argv if arg.endswith(".json") and "{out}" not in arg]
            self.assertTrue(inputs, case.name)
            for path in inputs:
                json.loads((ROOT / path).read_text())

    def test_case_names_are_unique(self):
        names = [case.name for case in gate.CASES]
        self.assertEqual(len(names), len(set(names)))

    def test_table_flags_only_failed_cases(self):
        text = gate.table([gate.judge("fast", gate.Sample(1.0, 10.0), gate.Sample(1.0, 10.0)),
                           gate.judge("slow", gate.Sample(10.0, 10.0), gate.Sample(20.0, 10.0))])
        self.assertIn("| fast |", text)
        self.assertIn("**slower**", text)
        self.assertEqual(text.count("**slower**"), 1)


if __name__ == "__main__":
    unittest.main()
