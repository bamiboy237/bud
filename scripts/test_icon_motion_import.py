import gzip
import json
import math
import unittest
import xml.etree.ElementTree as ET
from pathlib import Path

from sample_icon_motion import sample

ASSET = Path(__file__).resolve().parents[1] / "desktop-rune/assets/icons-in-motion/catalog.json.gz"


class MotionImportTest(unittest.TestCase):
    def test_native_catalog(self):
        catalog = json.loads(gzip.decompress(ASSET.read_bytes()))
        icons = catalog["icons"]
        self.assertEqual(catalog["version"], "1.87.0")
        self.assertEqual(len(icons), 2176)
        names = {entry["name"] for entry in icons}
        self.assertEqual(len(names), len(icons))
        self.assertTrue({"send", "search", "bell", "settings"} <= names)
        for icon in icons:
            self.assertTrue(icon["parts"], icon["name"])
            for part in icon["parts"]:
                self.assertIn(
                    ET.fromstring(part).tag,
                    {"path", "circle", "rect", "line", "ellipse", "polyline", "polygon"},
                )
            self.assertGreaterEqual(len(icon["frames"]), 30, icon["name"])
            self.assertGreater(len({json.dumps(f) for f in icon["frames"]}), 1, icon["name"])
            self.assertGreater(icon["period_ms"], 0, icon["name"])
            for frame in icon["frames"]:
                self.assertEqual(len({p[0] for p in frame}), len(frame))
                for index, matrix, opacity, dash, offset in frame:
                    self.assertTrue(0 <= index < len(icon["parts"]))
                    self.assertTrue(
                        matrix is None or len(matrix) == 6 and all(map(math.isfinite, matrix))
                    )
                    self.assertTrue(opacity is None or 0 <= opacity <= 1)
                    self.assertTrue(dash is None or all(v >= 0 and math.isfinite(v) for v in dash))
                    self.assertTrue(offset is None or math.isfinite(offset))

    def test_rotation_origin_and_timing(self):
        square = '<rect x="2" y="2" width="20" height="20"/>'
        motion = sample(
            "#icon-test>*{transform-origin:12px 12px;animation:test 2s linear infinite}"
            "@keyframes test{0%{transform:rotate(0)}100%{transform:rotate(360deg)}}",
            [square],
        )
        self.assertEqual(motion["period_ms"], 2000)
        self.assertEqual(motion["frames"][0], [])
        self.assertEqual(motion["frames"][15], [[0, (-1, 0, 0, -1, 24, 24), None, None, None]])

    def test_shorthand_resets_earlier_delay(self):
        path = '<path d="M0 0H24"/>'
        motion = sample(
            "#icon-test>:nth-child(2n){animation-delay:-1s}"
            "#icon-test .e2{animation:test 2s linear infinite}"
            "@keyframes test{0%{opacity:0}100%{opacity:1}}",
            [path, path],
        )
        self.assertEqual(motion["frames"][0], [[1, None, 0, None, None]])

    def test_dash_is_normalized_to_svg_units(self):
        motion = sample(
            "#icon-test>*{stroke-dasharray:1 2;animation:test 2s linear infinite}"
            "@keyframes test{0%{stroke-dashoffset:1}100%{stroke-dashoffset:0}}",
            ['<path d="M0 0H24"/>'],
        )
        self.assertEqual(motion["frames"][0], [[0, None, None, [24, 48], 24]])


if __name__ == "__main__":
    unittest.main()
