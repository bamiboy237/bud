#!/usr/bin/env python3
"""Convert a user-supplied Icons in motion archive to inert native gallery data."""

import argparse
import gzip
import html
import json
import re
import xml.etree.ElementTree as ET
from pathlib import Path
from zipfile import ZipFile

from sample_icon_motion import sample

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "desktop-rune/assets/icons-in-motion"
PRIMITIVES = {"path", "circle", "rect", "line", "ellipse", "polyline", "polygon"}
ATTRS = {
    "cx",
    "cy",
    "d",
    "fill",
    "height",
    "points",
    "r",
    "rx",
    "ry",
    "width",
    "x",
    "y",
    "x1",
    "x2",
    "y1",
    "y2",
}
NUMERIC = re.compile(r"[\d. ,eE+\-]+")
PATH = re.compile(r"[\d. ,Ee+\-MmZzLlHhVvCcSsQqTtAa]+")


def shape(value):
    element = ET.fromstring(value)
    if element.tag not in PRIMITIVES or len(element) or element.text or element.tail:
        raise ValueError(f"Unsupported icon primitive: {element.tag}")
    for key, val in element.attrib.items():
        allowed = key in ATTRS and (
            val in {"none", "currentColor"}
            if key == "fill"
            else (PATH if key == "d" else NUMERIC).fullmatch(val)
        )
        if not allowed:
            raise ValueError(f"Unsupported icon attribute: {key}")
    return ET.tostring(element, encoding="unicode").replace(" />", "/>")


def recipe(entry):
    _, verb, targets, noun, direction, *bounds = entry
    target = ":is(" + ",".join(f".e{i}" for i in targets) + ")" if targets else ">*"
    dx, dy = map(float, direction.split(",")) if direction else (0, -1)
    word = " and ".join(
        filter(
            None,
            [
                "up" if dy < 0 else "down" if dy > 0 else "",
                "left" if dx < 0 else "right" if dx > 0 else "",
            ],
        )
    )
    who = f"The {noun}" if noun else ""

    def origin(side="middle"):
        if targets and bounds:
            x, y, top, bottom = bounds[0]
            return (
                f"transform-origin:{x}px { {'middle': y, 'top': top, 'bottom': bottom}[side] }px;"
            )
        if targets:
            y = {"middle": "50%", "top": "0%", "bottom": "100%"}[side]
            return f"transform-box:fill-box;transform-origin:50% {y};"
        return f"transform-origin:12px { {'middle': 12, 'top': 2, 'bottom': 22}[side] }px;"

    def stag(step):
        return "".join(
            f"@ .e{part}{{animation-delay:{i * step:.2f}s}}"
            for i, part in enumerate(targets or range(1, 25))
            if i
        )

    def make(
        description,
        times,
        values,
        *,
        duration=1.8,
        easing="ease-in-out",
        props="",
        extra="",
        both=False,
    ):
        fill = " both" if both else ""
        css = f"@ {target}{{{props}animation:%a {duration}s {easing} infinite{fill}}}"
        css += f"{extra}@keyframes %a{{"
        for time, value in zip(times.split("|"), values.split("|"), strict=True):
            css += f"{time}{{{value}}}"
        return description, css + "}"

    def move(description, times, values, **kw):
        return make(description, times, "|".join("transform:" + v for v in values.split("|")), **kw)

    def rotate(description, times, degrees, **kw):
        return move(
            description, times, "|".join(f"rotate({d}deg)" for d in degrees.split("|")), **kw
        )

    if verb in {"draw", "sketch", "write"}:
        duration, easing, step, times, story = {
            "draw": (
                2,
                "ease-out",
                0.12,
                "0%,8%|50%,100%",
                "Gets struck through"
                if noun == "slash"
                else "Its lines write themselves in"
                if noun == "lines"
                else f"{who or 'It'} draws itself in",
            ),
            "sketch": (2.6, "ease-in-out", 0.1, "0%|55%,100%", "Sketches itself, stroke by stroke"),
            "write": (2.4, "ease-in-out", 0.15, "0%|45%,100%", "Writes itself in, line by line"),
        }[verb]
        return make(
            story,
            times,
            "stroke-dashoffset:1.02|stroke-dashoffset:0",
            duration=duration,
            easing=easing,
            props="stroke-dasharray:1 2;",
            extra=stag(step),
            both=True,
        )
    if verb == "turn":
        if targets:
            return move(
                f"{who} turns into place".strip(),
                "0%|40%|60%,100%",
                "rotate(0) scale(1)|rotate(90deg) scale(1.15)|rotate(90deg) scale(1)",
                easing="cubic-bezier(.6,0,.3,1.3)",
                props=origin(),
            )
        return rotate(
            "Turns all the way around",
            "0%|70%,100%",
            "0|360",
            duration=3,
            easing="cubic-bezier(.6,0,.3,1)",
            props=origin(),
        )
    if verb == "pulse":
        return move(
            f"{who} pulses" if who else "Pulses with a little energy",
            "0%,50%,100%|25%",
            "scale(1)|scale(1.18)",
            duration=1.6,
            props=origin(),
        )
    if verb == "pop":
        return make(
            f"{who} pops in" if who else "Pops into place",
            "0%|30%|42%,100%",
            "transform:scale(0);opacity:0|transform:scale(1.12);opacity:1|transform:scale(1);opacity:1",
            duration=2,
            easing="cubic-bezier(.3,1.4,.5,1)",
            props=origin(),
            extra=stag(0.1),
            both=True,
        )
    if verb == "nudge":
        points = [(0, 0), (3 * dx, 3 * dy), (-0.8 * dx, -0.8 * dy), (0.4 * dx, 0.4 * dy)]
        return move(
            f"{'The arrow nudges' if noun else 'Nudges'} {word}",
            "0%,70%,100%|30%|45%|58%",
            "|".join(f"translate({x:g}px,{y:g}px)" for x, y in points),
            duration=1.6,
        )
    if verb == "shoot":
        return make(
            f"Shoots {word}, then comes back around",
            "0%,15%|45%|46%|75%,100%",
            (
                f"transform:translate(0,0);opacity:1|"
                f"transform:translate({dx * 8:g}px,{dy * 8:g}px);opacity:0|"
                f"transform:translate({-dx * 7:g}px,{-dy * 7:g}px);opacity:0|"
                f"transform:translate(0,0);opacity:1"
            ),
        )
    if verb == "spin":
        return rotate(
            f"{who} spin around" if who else "Goes all the way around",
            "0%|70%,100%",
            f"0|{-360 if dx < 0 else 360}",
            duration=1.6,
            easing="cubic-bezier(.6,0,.3,1)",
            props=origin(),
        )
    if verb == "rock":
        return rotate("Rocks back, then forward", "0%,75%,100%|30%|55%", "0|-18|6", props=origin())
    if verb == "bars":
        return move(
            "Its bars grow, one by one",
            "0%|35%,100%",
            "scaleY(0)|scaleY(1)",
            duration=2.2,
            easing="cubic-bezier(.3,1.3,.5,1)",
            props="transform-box:fill-box;transform-origin:50% 100%;",
            extra=stag(0.12),
            both=True,
        )
    if verb == "waves":
        return make(
            "Sends out its signal, wave by wave",
            "0%|15%,60%|75%,100%",
            "opacity:.15|opacity:1|opacity:.15",
            easing="ease-out",
            extra=stag(0.15),
            both=True,
        )
    if verb == "beat":
        return move(
            f"{who} beats" if who else "Beats: lub, then dub",
            "0%|12%|22%|32%|46%,100%",
            "scale(1)|scale(1.16)|scale(.96)|scale(1.1)|scale(1)",
            duration=1.3,
            props=origin(),
        )
    if verb == "twinkle":
        return move(
            f"{who} twinkles" if who else "Twinkles",
            "0%,100%|30%|60%",
            "scale(1) rotate(0)|scale(.75) rotate(-15deg)|scale(1.1) rotate(8deg)",
            duration=2,
            props=origin(),
        )
    if verb == "swing":
        return rotate(
            f"{who} swings" if who else "Swings from the top",
            "0%|8%|20%|32%|44%|56%|66%,100%",
            "0|12|-10|7|-4|2|0",
            props=origin("top"),
        )
    if verb == "flicker":
        return make(
            f"{who} flickers" if who else "Flickers to life",
            "0%,100%|8%|14%|20%|26%",
            "opacity:1|opacity:.15|opacity:1|opacity:.3|opacity:1",
            easing="linear",
        )
    if verb == "drift":
        return move("Drifts by", "0%,100%|50%", "translateX(0)|translateX(1.8px)", duration=3)
    if verb == "sway":
        return rotate(
            "Sways gently", "0%,100%|30%|70%", "0|-5|4", duration=2.8, props=origin("bottom")
        )
    if verb == "ring":
        return rotate(
            "Rattles for attention",
            "0%,35%,100%|5%,15%|10%,20%|25%|30%",
            "0|-12|12|-8|6",
            duration=1.6,
            props=origin(),
        )
    if verb == "wave":
        return rotate(
            "Swings into action", "0%,50%,100%|10%,30%|20%,40%", "0|12|-7", props=origin("bottom")
        )
    if verb == "drive":
        return make(
            "Heads off, then comes back around",
            "0%,10%|45%|46%|80%,100%",
            "transform:translateX(0);opacity:1|transform:translateX(16px);opacity:0|transform:translateX(-16px);opacity:0|transform:translateX(0);opacity:1",
            duration=2.6,
        )
    if verb == "blink":
        return move(
            "Blinks", "0%,40%,52%,100%|46%", "scaleY(1)|scaleY(.1)", duration=2.6, props=origin()
        )
    if verb == "hop":
        return move(
            "Hops twice",
            "0%,30%,60%,100%|15%,45%",
            "translateY(0)|translateY(-2.5px)",
            duration=1.6,
        )
    if verb == "bounce":
        return make(
            "Bounces in",
            "0%|30%|38%|48%,100%",
            (
                "transform:translateY(-5px) scale(1,1);opacity:0|"
                "transform:translateY(0) scale(1,1);opacity:1|"
                "transform:translateY(0) scale(1.06,.94)|"
                "transform:translateY(0) scale(1,1);opacity:1"
            ),
            duration=2,
            easing="ease-in",
            props="transform-origin:12px 22px;",
            both=True,
        )
    if verb == "drop":
        return make(
            f"{who} drops in" if who else "Drops in and settles",
            "0%|30%|38%|46%,100%",
            "transform:translateY(-5px);opacity:0|transform:translateY(0);opacity:1|transform:translateY(.8px)|transform:translateY(0);opacity:1",
            duration=2,
            easing="ease-out",
            both=True,
        )
    if verb == "lift":
        return move(
            "Lifts off the page, then settles",
            "0%,70%,100%|30%|55%",
            "translateY(0) rotate(0)|translateY(-1.5px) rotate(-4deg)|translateY(0) rotate(1deg)",
            duration=2,
            props="transform-origin:12px 20px;",
        )
    if verb == "tilt":
        return rotate(
            "Tips and settles", "0%,100%|25%|75%", "0|-7|7", duration=2, props=origin("bottom")
        )
    if verb == "tick":
        return rotate(
            "Ticks all the way around",
            "0%|100%",
            "0|360",
            duration=2.4,
            easing="steps(12)",
            props=origin(),
        )
    if verb == "bob":
        return move(
            f"{who} bobs to the beat" if who else "Bobs to the beat",
            "0%,50%,100%|25%|75%",
            "rotate(0) translateY(0)|rotate(-6deg) translateY(-1px)|rotate(6deg) translateY(-1px)",
            duration=1,
            props="transform-origin:12px 22px;",
        )
    if verb == "wobble":
        return rotate(
            "Wobbles, then steadies",
            "0%,60%,100%|10%|20%|30%|40%|50%",
            "0|-10|10|-8|6|-3",
            props=origin(),
        )
    if verb == "orbit":
        return move(
            f"{who} sweeps in a circle" if who else "Sweeps in a slow circle",
            "0%|15%|85%|100%",
            (
                "rotate(0) translate(0) rotate(0)|"
                "rotate(0) translate(1.5px) rotate(0)|"
                "rotate(360deg) translate(1.5px) rotate(-360deg)|"
                "rotate(360deg) translate(0) rotate(-360deg)"
            ),
            duration=2,
            props=origin(),
        )
    if verb == "scribble":
        return move(
            "Scribbles a line",
            "0%,60%,100%|15%,45%|30%",
            (
                "translate(0,0) rotate(0)|"
                "translate(1.5px,-1px) rotate(-4deg)|"
                "translate(3px,0) rotate(0)"
            ),
            duration=1.6,
            props="transform-origin:3px 21px;",
        )
    raise ValueError(f"Unknown animation recipe: {verb}")


CSS_TOKENS = re.compile(r"[a-zA-Z0-9 @%.,:;(){}*+>\-\s]+")
CSS_PROPS = {
    "animation",
    "animation-delay",
    "transform-box",
    "transform-origin",
    "transform",
    "stroke-dasharray",
    "stroke-dashoffset",
    "opacity",
    "animation-timing-function",
}


def safe_css(name, css):
    if not CSS_TOKENS.fullmatch(css) or re.search(r"\b(?:url|expression|import)\s*[( ]", css, re.I):
        raise ValueError(f"Rejected CSS: {name}")
    for clause in re.findall(r"\{([^{}]+)\}", css):
        for declaration in clause.split(";"):
            if declaration.strip() and declaration.split(":", 1)[0].strip() not in CSS_PROPS:
                raise ValueError(f"Unsupported CSS declaration: {name}: {declaration}")
    scoped = re.sub(r"@(?=[ >])", f"#icon-{name}", css)
    return re.sub(r"%(?=[a-z])", f"im-{name}-", scoped)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("archive", type=Path)
    p.add_argument("--output", type=Path, default=OUT / "catalog.json.gz")
    p.add_argument("--only", nargs="+")
    args = p.parse_args()
    with ZipFile(args.archive) as z:
        data = json.loads(z.read("data.json"))
        homepage = z.read("index.html").decode()
    names = data["icons"].keys()
    specs = {e[0]: e for e in data["spec"]}
    hand = {n: (story, css) for n, story, css in data["hand"]}
    if set(names) - (specs.keys() | hand.keys()):
        raise ValueError("An icon has no animate recipe")
    entries = []
    for name in sorted(args.only or names):
        if not re.fullmatch(r"[a-z0-9-]+", name):
            raise ValueError(f"Invalid icon name: {name}")
        description, css = hand[name] if name in hand else recipe(specs[name])
        entries.append(
            {
                "name": name,
                "tags": data["tags"][name],
                "description": description,
                "parts": [shape(value) for value in data["icons"][name]],
                "css": safe_css(name, css),
            }
        )
    args.output.parent.mkdir(parents=True, exist_ok=True)
    pending = args.output.with_suffix(".tmp")
    with pending.open("w", encoding="utf8") as out:
        out.write('{"version":' + json.dumps(data["ver"]) + ',"icons":[\n')
        for i, item in enumerate(entries):
            css = item.pop("css")
            item.update(sample(css, item["parts"]))
            if i:
                out.write(",\n")
            out.write(json.dumps(item, ensure_ascii=False, separators=(",", ":")))
        out.write("\n]}\n")
    if args.output.suffix == ".gz":
        pending.write_bytes(gzip.compress(pending.read_bytes(), mtime=0))
    pending.replace(args.output)
    if not args.only:
        send_motion = next(item for item in entries if item["name"] == "send")
        (args.output.parent / "send-motion.json").write_text(
            json.dumps(send_motion, ensure_ascii=False, separators=(",", ":")) + "\n",
            encoding="utf8",
        )
    if not args.only:
        notice = re.search(r"<pre>(ISC License.*?)</pre>", homepage, re.S)
        if not notice:
            raise ValueError("Original icon notices not found")
        send = (
            '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" '
            'fill="none" stroke="currentColor" stroke-width="1.65" '
            'stroke-linecap="round" stroke-linejoin="round">'
            + "".join(shape(part) for part in data["icons"]["send"])
            + "</svg>\n"
        )
        (args.output.parent / "send.svg").write_text(send, encoding="utf8")
        (args.output.parent / "THIRD-PARTY-NOTICES.txt").write_text(
            html.unescape(notice[1]) + "\n", encoding="utf8"
        )


if __name__ == "__main__":
    main()
