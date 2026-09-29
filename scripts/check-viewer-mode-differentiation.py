#!/usr/bin/env python3
"""Check that GIWRI presentation modes remain distinct at coarse scale.

The test intentionally removes text/detail and most color information:
- convert to grayscale;
- blur heavily;
- downsample to a tiny signature;
- subtract each signature's own mean luminance.

What remains is broad spatial massing, enclosure, density, and field geometry.
This is presentation acceptance only; it says nothing about GIWRI semantics.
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
        help="Minimum mean-centered blurred grayscale RMS difference per pair.",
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
        result = "PASS" if score >= args.minimum_rms else "FAIL"
        print(
            f"  {left:8s} vs {right:8s}: RMS={score:.2f} "
            f"(minimum {args.minimum_rms:.2f}) {result}"
        )
        failed |= score < args.minimum_rms

    if failed:
        print(
            f"{args.surface_label} profiles converge after blur: change silhouette, massing, "
            "enclosure, density, or spatial organization rather than relying "
            "on text, fine ornament, hue, or global brightness."
        )
        return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
