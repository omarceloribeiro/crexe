import unittest
from verify_native import verify_glibc


class GlibcTests(unittest.TestCase):
    def test_numeric_baseline(self):
        self.assertEqual(verify_glibc('GLIBC_2.9 GLIBC_2.35 GLIBC_2.2.5'), '2.35')
        for text in ('', 'GLIBC_2.43', 'GLIBC_2.36 GLIBC_2.34', 'GLIBC_PRIVATE GLIBC_2.35'):
            with self.assertRaises(ValueError):
                verify_glibc(text)
