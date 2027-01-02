import unittest

from e11_review import review


class ReviewTests(unittest.TestCase):
    def setUp(self):
        self.pairs = [dict(sha="a"*40, expected="b"*40, origin="c"*40, blame="b"*40),
                      dict(sha="d"*40, expected="e"*40, origin=None, blame=None)]
        self.labels = [dict(fix="a"*40, reference="b"*40, origin="c"*40, label="regression", reason="setter"),
                       dict(fix="d"*40, reference="e"*40, origin="", label="configuration", reason="flag")]

    def test_corrected_origin_replaces_hint_and_excludes_configuration(self):
        metrics, selected = review(self.pairs, self.labels)
        self.assertEqual(len(selected), 1)
        self.assertEqual(metrics["anchors"]["recall"], 1)
        self.assertEqual(metrics["blame"]["precision"], 0)
        self.assertEqual(self.pairs[0]["expected"], "b"*40)

    def test_missing_and_duplicate_decisions_are_errors(self):
        with self.assertRaises(ValueError):
            review(self.pairs, self.labels[:1])
        with self.assertRaises(KeyError):
            review(self.pairs, self.labels * 2)
