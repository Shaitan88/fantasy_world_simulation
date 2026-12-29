import unittest
from run_profiles import parse_metrics,summarize


class ProfileParsing(unittest.TestCase):
    def test_plain_medians(self):
        rows=[]
        for elapsed in (10,12,14):
            rows.extend(parse_metrics(f"workers=1 entities=256 draws=8 elapsed_ms={elapsed}\nworkers=2 entities=256 draws=8 elapsed_ms=6", "scheduler", False))
        result=summarize(rows)
        self.assertEqual(result[0]["median_ms"],12)
        self.assertEqual(result[1]["speedup_vs_one"],2)
    def test_profile(self):
        rows=parse_metrics("cycles=100 commit_s=0.1 commits_per_s=7000\nPROFILE phase=Audit count=1 total_ns=42\nPROFILE_COUNTERS jobs=0", "simulation", True)
        self.assertEqual(rows[0]["phases"]["Audit"]["total_ns"],42)
        self.assertEqual(summarize(rows)[0]["median_commits_per_s"],7000)
    def test_missing_data(self):
        with self.assertRaises(ValueError):
            parse_metrics("workers=1 entities=256 draws=8 elapsed_ms=3", "scheduler", True)
        with self.assertRaises(ValueError):
            parse_metrics("", "scheduler", False)
    def test_partial_summary(self):
        rows=parse_metrics("workers=2 entities=256 draws=8 elapsed_ms=3","scheduler",False)
        self.assertNotIn("speedup_vs_one",summarize(rows)[0])


if __name__=="__main__":unittest.main()
