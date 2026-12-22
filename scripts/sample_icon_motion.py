"""Deterministically sample the archive's restricted CSS motion vocabulary."""

import importlib
import math
import re
import xml.etree.ElementTree as ET
from functools import cache

NUM = r"[+-]?(?:\d*\.\d+|\d+\.?\d*)"
N = re.compile(NUM)
DUR = re.compile(rf"({NUM})s")
ARGS = re.compile(r"([a-zA-Z]+)\(([^()]+)\)")
IDENTITY = (1, 0, 0, 1, 0, 0)
TIMINGS = {
    "linear": (0, 0, 1, 1),
    "ease": (0.25, 0.1, 0.25, 1),
    "ease-in": (0.42, 0, 1, 1),
    "ease-out": (0, 0, 0.58, 1),
    "ease-in-out": (0.42, 0, 0.58, 1),
}


def blocks(css):
    start = 0
    while (opening := css.find("{", start)) != -1:
        depth, i = 1, opening + 1
        while depth and i < len(css):
            depth += (css[i] == "{") - (css[i] == "}")
            i += 1
        if depth:
            raise ValueError("Unbalanced motion blocks")
        yield css[start:opening].strip(), css[opening + 1 : i - 1].strip()
        start = i


def declarations(css):
    return dict(d.strip().split(":", 1) for d in css.split(";") if d.strip())


def matches(selector, i):
    if selector == ">*":
        return True
    classes = [int(x) for x in re.findall(r"\.e(\d+)", selector)]
    if ":not" in selector:
        return i not in classes
    if classes:
        return i in classes
    if ":nth-child(2n)" in selector:
        return not i % 2
    if match := re.search(r":nth-child\(-n\+(\d+)\)", selector):
        return i <= int(match[1])
    raise ValueError(f"Unknown part selector {selector}")


def _num(text: str) -> float:
    match = N.search(text)
    if match is None:
        raise ValueError(f"Expected numeric value in {text!r}")
    return float(match[0])


def ease(t, mode):
    if mode.startswith("steps("):
        n = int(_num(mode))
        return math.floor(t * n) / n
    if mode == "linear":
        return t
    if mode.startswith("cubic-bezier"):
        x1, y1, x2, y2 = map(float, N.findall(mode))
    else:
        x1, y1, x2, y2 = TIMINGS[mode]

    def curve(n, p1, p2):
        return 3 * (1 - n) ** 2 * n * p1 + 3 * (1 - n) * n * n * p2 + n**3

    a, b = 0, 1
    for _ in range(15):
        c = (a + b) / 2
        if curve(c, x1, x2) < t:
            a = c
        else:
            b = c
    return curve((a + b) / 2, y1, y2) if 0 < t < 1 else t


def multiply(p, q):
    a, b, c, d, e, f = p
    g, h, i, j, k, ty = q
    return (
        a * g + c * h,
        b * g + d * h,
        a * i + c * j,
        b * i + d * j,
        a * k + c * ty + e,
        b * k + d * ty + f,
    )


def op(name, v):
    x = v[0]
    y = v[1] if len(v) > 1 else 0
    if name == "rotate":
        s, c = math.sin(math.radians(x)), math.cos(math.radians(x))
        return c, s, -s, c, 0, 0
    if name == "translate":
        return 1, 0, 0, 1, x, y
    if name == "translateX":
        return 1, 0, 0, 1, x, 0
    if name == "translateY":
        return 1, 0, 0, 1, 0, x
    if name == "scale":
        return x, 0, 0, v[-1], 0, 0
    if name == "scaleX":
        return x, 0, 0, 1, 0, 0
    if name == "scaleY":
        return 1, 0, 0, x, 0, 0
    if name == "skewX":
        return 1, 0, math.tan(math.radians(x)), 1, 0, 0
    if name == "skewY":
        return 1, math.tan(math.radians(x)), 0, 1, 0, 0
    raise ValueError(f"Unknown motion transform: {name}")


@cache
def parse_transform(transform):
    return tuple(
        (name, tuple(map(float, N.findall(value)))) for name, value in ARGS.findall(transform)
    )


def matrix(operations):
    m = IDENTITY
    for name, params in operations:
        m = multiply(m, op(name, params))
    return m


def interpolate(prop, old, new, t):
    if prop != "transform":
        return float(old) * (1 - t) + float(new) * t
    a, b = parse_transform(old), parse_transform(new)

    def signature(ops):
        return [(name, len(v)) for name, v in ops]

    if not a:
        a = tuple((n, (1 if n.startswith("scale") else 0,) * len(v)) for n, v in b)
    if not b:
        b = tuple((n, (1 if n.startswith("scale") else 0,) * len(v)) for n, v in a)
    if signature(a) == signature(b):
        return matrix(
            (n, tuple(x * (1 - t) + y * t for x, y in zip(v, w, strict=True)))
            for (n, v), (_, w) in zip(a, b, strict=True)
        )
    return tuple(x * (1 - t) + y * t for x, y in zip(matrix(a), matrix(b), strict=True))


@cache
def geometry(markup):
    el = ET.fromstring(markup)

    def value(k, fallback=0):
        return float(el.get(k, fallback))

    if el.tag == "path":
        parse_path = importlib.import_module("svgpathtools").parse_path
        path = parse_path(el.get("d"))
        if not path:
            return (0, 0, 0, 0), 0
        x1, x2, y1, y2 = path.bbox()
        return (x1, y1, x2 - x1, y2 - y1), path.length(error=1e-5)
    if el.tag in {"polyline", "polygon"}:
        xy = list(map(float, N.findall(el.get("points", ""))))
        x, y = xy[::2], xy[1::2]
        points = list(zip(x, y, strict=False))
        if el.tag == "polygon":
            points += points[:1]
        return (min(x), min(y), max(x) - min(x), max(y) - min(y)), sum(
            math.dist(p, q) for p, q in zip(points, points[1:], strict=False)
        )
    if el.tag == "line":
        x, y, a, b = [value(k) for k in ("x1", "y1", "x2", "y2")]
        return (min(x, a), min(y, b), abs(x - a), abs(y - b)), math.hypot(a - x, b - y)
    if el.tag == "rect":
        x, y, w, h = [value(k) for k in ("x", "y", "width", "height")]
        radius = min(value("rx"), w / 2, h / 2)
        return (x, y, w, h), 2 * (w + h) - 8 * radius + 2 * math.pi * radius
    a, b = (value("r"),) * 2 if el.tag == "circle" else (value("rx"), value("ry"))
    length = math.pi * (3 * (a + b) - math.sqrt((3 * a + b) * (a + 3 * b)))
    return (value("cx") - a, value("cy") - b, 2 * a, 2 * b), length


def origin(style, markup):
    if style.get("transform-box") == "fill-box":
        x, y, w, h = geometry(markup)[0]
    else:
        x, y, w, h = 0, 0, 24, 24
    raw = style.get("transform-origin", "0 0").split()
    if raw == ["center"]:
        raw = ["50%", "50%"]
    ox, oy = (
        _num(v) * (d / 100 if v.endswith("%") else 1) for v, d in zip(raw, [w, h], strict=True)
    )
    return x + ox, y + oy


def animation_item(value, keyframes, delay):
    if value == "none":
        return None
    key, rest = value.split(" ", 1)
    times = DUR.findall(rest)
    dur = round(float(times[0]) * 1000)
    delay = (
        round(float(delay.removesuffix("s")) * 1000)
        if delay
        else round(float(times[1]) * 1000)
        if len(times) > 1
        else 0
    )
    mode = re.search(
        r"cubic-bezier\([^)]*\)|steps\([^)]*\)|\b(?:ease-in-out|ease-in|ease-out|ease|linear)\b",
        rest,
    )
    return dur, delay, mode[0] if mode else "ease", keyframes[key]


def at(keyframes, t, easing):
    for i, (offset, value) in enumerate(keyframes):
        if t <= offset:
            if i == 0:
                old_offset, old = offset, value
            else:
                old_offset, old = keyframes[i - 1]
            return (
                old,
                value,
                ease((t - old_offset) / (offset - old_offset), easing)
                if offset > old_offset
                else 1,
            )
    return keyframes[-1][1], keyframes[-1][1], 1


def sample(css, shapes):
    keyframes, rules = {}, []
    for selector, body in blocks(css):
        if selector.startswith("@keyframes "):
            frame_props = {}
            for offsets, block in blocks(body):
                for prop, val in declarations(block).items():
                    frame_props.setdefault(prop, {}).update(
                        {float(o.strip().removesuffix("%")) / 100: val for o in offsets.split(",")}
                    )
            defaults = {"opacity": "1", "transform": "none", "stroke-dashoffset": "0"}
            for prop, points in frame_props.items():
                points.setdefault(0, defaults[prop])
                points.setdefault(1, defaults[prop])
            keyframes[selector.split()[1]] = {
                prop: sorted(points.items()) for prop, points in frame_props.items()
            }
        else:
            matched = re.match(r"(#icon-[\w-]+)\s*(.*)", selector)
            if matched is None:
                raise ValueError(f"Unexpected motion selector {selector!r}")
            _, target = matched.groups()
            rules.append((target, declarations(body)))
    all_animations, metadata, period = [], [], 1
    for i, shape in enumerate(shapes, 1):
        style = {}
        ordered = sorted((r for r in rules if matches(r[0], i)), key=lambda rule: rule[0] != ">*")
        for _, values in ordered:
            if "animation" in values:
                style.pop("animation-delay", None)  # Shorthand resets longhands.
            style.update(values)
        icons = [
            animation_item(item.strip(), keyframes, style.get("animation-delay"))
            for item in re.split(r",\s*(?![^()]*\))", style.get("animation", "none"))
        ]
        icons = [x for x in icons if x]
        all_animations.append(icons)
        for dur, _, _, _ in icons:
            period = math.lcm(period, dur)
        dash = [float(x) for x in N.findall(style.get("stroke-dasharray", ""))]
        length = geometry(shape)[1] if dash else 0
        metadata.append((origin(style, shape), length, dash))
    if period > 10000:
        raise ValueError(f"Excessive loop period: {period}")
    count = max(30, math.ceil(period / 100)) if period > 1 else 1
    frames = []

    def q(x):
        return round(x, 3) or 0

    for i in range(count):
        t = period + period * i / count
        frame = []
        for index, animations in enumerate(all_animations):
            values = {}
            for duration, delay, easing, points in animations:
                progress = ((t - delay) % duration) / duration
                for prop, path in points.items():
                    values[prop] = interpolate(prop, *at(path, progress, easing))
            (x, y), length, dash = metadata[index]
            a, b, c, d, e, f = values.get("transform", IDENTITY)
            m = tuple(map(q, (a, b, c, d, e + x - a * x - c * y, f + y - b * x - d * y)))
            m = m if m != IDENTITY else None
            opacity = q(max(0, min(1, values.get("opacity", 1))))
            opacity = opacity if opacity != 1 else None
            offset = values.get("stroke-dashoffset", 0)
            dashes = [q(v * length) for v in dash] if dash and length else None
            shift = q(offset * length) or None
            if m or opacity is not None or dashes:
                frame.append([index, m, opacity, dashes, shift])
        frames.append(frame)
    return {"period_ms": period, "frames": frames}
