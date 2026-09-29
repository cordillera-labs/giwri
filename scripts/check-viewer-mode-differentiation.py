#!/usr/bin/env python3
"""Check that GIWRI presentation modes remain distinct at coarse scale.

The test intentionally removes text/detail and most color information:
- convert to grayscale;
- blur heavily;
- downsample to a tiny signature;
- subtract each signature's own mean luminance.

What remains is broad spatial massing, enclosure, density, and field geometry.
Subdued must separate strongly from the authored profiles. Ritual and Deranged
are allowed to share a durable chassis, so their coarse-distance floor is lower:
Deranged may differentiate through field density and rendering energy rather
than physically deforming the interface. This is presentation acceptance only;
it says nothing about GIWRI semantics.
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path

from PIL import Image, ImageFilter, ImageStat


def signature(path: Path) -> list[float]:
    with Image.open(path) as source:
        image = source.convert("L")
        # A large blur destroys labels, fine rails, and small ornament before the
        # image is reduced to a coarse 44x30 spatial signature.
        image = image.filter(ImageFilter.GaussianBlur(radius=18))
        image = image.resize((44, 30), Image.Resampling.LANCZOS)
        values = [float(value) for value in image.getdata()]
    mean = sum(values) / len(values)
    return [value - mean for value in values]


def rms_difference(left: list[float], right: list[float]) -> float:
    return math.sqrt(
        sum((a - b) ** 2 for a, b in zip(left, right, strict=True)) / len(left)
    )


def contrast(signature_values: list[float]) -> float:
    return math.sqrt(
        sum(value**2 for value in signature_values) / len(signature_values)
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("ritual", type=Path)
    parser.add_argument("subdued", type=Path)
    parser.add_argument("deranged", type=Path)
    parser.add_argument(
        "--surface-label",
        default="Viewer",
        help="Human-readable surface name for diagnostics.",
    )
    parser.add_argument(
        "--minimum-rms",
        type=float,
        default=2.0,
        help="Minimum coarse RMS difference for pairs involving Subdued.",
    )
    parser.add_argument(
        "--minimum-ritual-deranged-rms",
        type=float,
        default=0.75,
        help=(
            "Lower coarse RMS floor for Ritual vs Deranged, which intentionally "
            "share durable apparatus geometry."
        ),
    )
    args = parser.parse_args()

    paths = {
        "ritual": args.ritual,
        "subdued": args.subdued,
        "deranged": args.deranged,
    }
    missing = [str(path) for path in paths.values() if not path.is_file()]
    if missing:
        parser.error("missing screenshot(s): " + ", ".join(missing))

    signatures = {name: signature(path) for name, path in paths.items()}
    pairs = [
        ("subdued", "ritual"),
        ("ritual", "deranged"),
        ("subdued", "deranged"),
    ]

    failed = False
    print(f"Blurred {args.surface_label} mode differentiation")
    for name, values in signatures.items():
        print(f"  {name:8s} coarse contrast RMS = {contrast(values):.2f}")

    for left, right in pairs:
        score = rms_difference(signatures[left], signatures[right])
        minimum = (
            args.minimum_ritual_deranged_rms
            if {left, right} == {"ritual", "deranged"}
            else args.minimum_rms
        )
        result = "PASS" if score >= minimum else "FAIL"
        print(
            f"  {left:8s} vs {right:8s}: RMS={score:.2f} "
            f"(minimum {minimum:.2f}) {result}"
        )
        failed |= score < minimum

    if failed:
        print(
            f"{args.surface_label} profiles converge after blur. Keep Subdued "
            "structurally quiet; Ritual and Deranged may share the same chassis, "
            "with Deranged differentiating through field extent, density, layering, "
            "and rendering energy rather than physical misregistration."
        )
        return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
