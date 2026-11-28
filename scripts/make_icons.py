"""Build AgentCD's app icons from the logo artwork.

The artwork has a transparent background with faint white specks left around its rounded square.
This script keeps only the rounded square (alpha mask rebuilt from its bounding box), then writes
the source images that `tauri icon` and the UI use.

Usage: python scripts/make_icons.py <logo.png>
"""
import argparse
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parents[1]


def rounded_mask(size, radius, scale=4):
    big = Image.new("L", (size * scale, size * scale), 0)
    ImageDraw.Draw(big).rounded_rectangle(
        (0, 0, size * scale - 1, size * scale - 1), radius=radius * scale, fill=255
    )
    return big.resize((size, size), Image.LANCZOS)


def clean(source):
    image = Image.open(source).convert("RGBA")
    alpha = image.getchannel("A")
    solid = alpha.point(lambda value: 255 if value > 200 else 0)
    box = solid.getbbox()
    if box is None:
        raise SystemExit("logo has no opaque body")
    left, top, right, bottom = box
    side = max(right - left, bottom - top)
    cx, cy = (left + right) // 2, (top + bottom) // 2
    body = image.crop((cx - side // 2, cy - side // 2, cx - side // 2 + side, cy - side // 2 + side))
    mask = rounded_mask(side, round(side * 0.2237))
    body.putalpha(ImageChops.darker(body.getchannel("A"), mask))
    return body


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("logo", type=Path)
    args = parser.parse_args()
    body = clean(args.logo)

    out = ROOT / "assets" / "icon"
    out.mkdir(parents=True, exist_ok=True)
    tight = body.resize((1024, 1024), Image.LANCZOS)
    tight.save(out / "icon-1024.png")

    # macOS icon grid: 824 px body centered on a 1024 canvas.
    padded = Image.new("RGBA", (1024, 1024), (0, 0, 0, 0))
    padded.alpha_composite(body.resize((824, 824), Image.LANCZOS), (100, 100))
    padded.save(out / "icon-macos-1024.png")

    tight.save(
        out / "icon-windows.ico",
        sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)],
    )

    brand = ROOT / "src" / "assets" / "brand"
    brand.mkdir(parents=True, exist_ok=True)
    for size in (64, 128):
        body.resize((size, size), Image.LANCZOS).save(brand / f"logo-{size}.png")

    for size in (16, 32):
        body.resize((size, size), Image.LANCZOS).resize((size * 8, size * 8), Image.NEAREST).save(
            out / f"preview-{size}px-x8.png"
        )
    print("icons written to", out)


if __name__ == "__main__":
    main()
