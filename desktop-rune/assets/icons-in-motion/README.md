# Icons in Motion

The gallery catalog contains all 2,176 SVGs from the supplied **Icons in Motion** export: 141 hand-tuned animations and 2,035 family animations. The export includes a hand-tuned `clock` animation without a matching SVG; the source gallery also omits it.

Lucide 1.87.0 and its Feather-derived artwork are credited in [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The catalog contains sanitized SVG primitives and sampled motion data only, not the export's HTML, CSS, fonts, JavaScript, or dependencies.

## Regenerate

Install `svgpathtools` in a Python environment and run from the repository root:

```sh
python scripts/import-icon-motion.py "Icons in motion (Copy).zip"
python -m unittest discover -s scripts -p 'test_icon_motion_import.py'
```

The importer interprets the export's restricted animation syntax offline, including easing, per-part timing and origins, and stroke reveals. It samples each repeating cycle into 30 evenly spaced frames (more for cycles longer than three seconds). Native playback draws those samples rather than running CSS. The leading delay of a stagger is sampled once the loop is established. Sub-frame transitions are approximated at this sampling rate.

Coordinates and dash lengths use a 24 × 24 viewport. A frame lists only modified parts: `[zero_based_index, affine_matrix, opacity, dash_array, dash_offset]`; `null` means the corresponding default. The affine matrix follows SVG's `matrix(a b c d e f)` order.
