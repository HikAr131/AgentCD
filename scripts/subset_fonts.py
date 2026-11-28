"""Build or verify the bundled, OFL-licensed Resource Han Rounded subset ("AgentCD Sans").

Adapted from HikariTimer's ui/scripts/subset_fonts.py (same upstream font, same checks).
Usage:
  python scripts/subset_fonts.py <ResourceHanRoundedCN-Medium.ttf>   rebuild
  python scripts/subset_fonts.py --check                              verify without the source
"""
import argparse
import hashlib
import json
from pathlib import Path

import brotli
from fontTools import __version__ as fonttools_version, subset
from fontTools.ttLib import TTFont

SOURCE_SHA256 = "b2ec1727fbc04b70255db6cb71be0eca3b7a7167ef11655059c5576cc920143f"
UPSTREAM_COMMIT = "e2aa86c72809c2c42a54ac810b82aeb3236ba267"
LICENSE_SHA256 = "7abe5f490780cd2fd5a67502b993e244ef87d631fb7b98244e9819ff590da4af"
LICENSE_FILE = "Resource-Han-Rounded-0.990-OFL.txt"
FONT_FILE = "AgentCDSans-Medium.woff2"
FAMILY = "AgentCD Sans"

ROOT = Path(__file__).resolve().parents[1]
FONTS = ROOT / "public" / "fonts"
MANIFEST = ROOT / "docs" / "font-sources.json"


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def names(font):
    return {
        str(key): sorted({record.toUnicode() for record in font["name"].names if record.nameID == key})
        for key in (0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 13, 14, 16, 17)
        if any(record.nameID == key for record in font["name"].names)
    }


def requested_characters():
    common = set()
    for leading in range(0xB0, 0xD8):
        for trailing in range(0xA1, 0xFF):
            try:
                common.update(bytes([leading, trailing]).decode("gb2312"))
            except UnicodeDecodeError:
                pass
    characters = set(common)
    characters.update(chr(code) for code in range(0x20, 0x7F))
    characters.update("，。！？：；、（）《》「」『』【】—–…·“”‘’→←↑↓↗›‹✓%°")
    for path in sorted((ROOT / "src").rglob("*")):
        if path.suffix in {".vue", ".ts", ".css", ".json", ".txt"}:
            characters.update(path.read_text(encoding="utf-8"))
    for path in sorted((ROOT / "src-tauri" / "src").rglob("*.rs")):
        characters.update(path.read_text(encoding="utf-8"))
    return common, {ord(character) for character in characters if character.isprintable()}


def find_css():
    for path in sorted((ROOT / "src").rglob("*.css")):
        text = path.read_text(encoding="utf-8")
        if "@font-face" in text:
            return path, text
    raise ValueError("No @font-face found under src/")


def verify(common, requested, manifest):
    if sorted(path.name for path in FONTS.glob("*.woff2")) != [FONT_FILE]:
        raise ValueError("Only the single Medium subset may be bundled")
    entry = manifest["fonts"][0]
    target = FONTS / FONT_FILE
    if entry["sha256"] != digest(target) or entry["bytes"] != target.stat().st_size:
        raise ValueError("Bundled subset does not match docs/font-sources.json")
    if manifest["sourceSha256"] != SOURCE_SHA256:
        raise ValueError("Source hash differs from the verified upstream font")
    if digest(FONTS / LICENSE_FILE) != LICENSE_SHA256:
        raise ValueError("Bundled OFL text differs from the pinned upstream license")
    with TTFont(target) as font:
        cmap = set(font.getBestCmap())
        required = {ord(c) for c in common} | {code for code in requested if 0x3400 <= code <= 0x9FFF}
        missing = sorted(required - cmap)
        if missing:
            raise ValueError("Missing common/UI Chinese characters: " + ", ".join(f"U+{c:04X}" for c in missing))
        if names(font) != entry["names"] or font["OS/2"].usWeightClass != 500:
            raise ValueError("Bundled names or Medium weight differ from the manifest")
    css_path, css = find_css()
    if css.count("@font-face") != 1 or FONT_FILE not in css or "font-weight: 500" not in css:
        raise ValueError(f"{css_path} must load only the static Medium face")
    styles = "".join(p.read_text(encoding="utf-8") for p in (ROOT / "src").rglob("*.css"))
    if "font-synthesis: none" not in styles:
        raise ValueError("Font synthesis must stay disabled")
    print(f"Font verified: {len(common)} GB2312 level-one characters; all UI/backend Chinese covered; one static Medium")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path, nargs="?")
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    common, requested = requested_characters()
    if args.check:
        verify(common, requested, json.loads(MANIFEST.read_text(encoding="utf-8")))
        return
    if args.source is None:
        parser.error("source TTF is required when rebuilding; use --check to verify")
    original = args.source.resolve()
    if digest(original) != SOURCE_SHA256:
        raise ValueError("Source hash differs from the verified upstream v0.990 Medium TTF")
    FONTS.mkdir(parents=True, exist_ok=True)
    target = FONTS / FONT_FILE
    options = subset.Options()
    options.flavor = "woff2"
    options.name_IDs = ["*"]
    options.name_languages = ["*"]
    options.recalc_timestamp = False
    font = subset.load_font(str(original), options)
    original_names = names(font)
    available = set(font.getBestCmap())
    worker = subset.Subsetter(options)
    worker.populate(unicodes=requested & available)
    worker.subset(font)
    renamed = {1: FAMILY, 2: "Medium", 3: f"{FAMILY} Medium; 0.990; subset", 4: f"{FAMILY} Medium",
               6: "AgentCDSans-Medium", 16: FAMILY, 17: "Medium"}
    for record in font["name"].names:
        if record.nameID in renamed:
            record.string = renamed[record.nameID].encode(record.getEncoding())
    subset.save_font(font, str(target), options)
    with TTFont(target) as bundled:
        bundled_names = names(bundled)
        covered = set(bundled.getBestCmap())
    manifest = {
        "family": "Resource Han Rounded CN",
        "bundledFamily": FAMILY,
        "version": "0.990",
        "weight": "Medium",
        "weightClass": 500,
        "sourceBytes": original.stat().st_size,
        "sourceSha256": SOURCE_SHA256,
        "sourceArchive": "https://github.com/CyanoHao/Resource-Han-Rounded/releases/download/v0.990/RHR-CN-0.990.7z",
        "sourceArchiveSha256": "e7005f7b4a7a0b8352d32c4a1358ff47564eb73be7fdb2db00d9f792755e9dc7",
        "upstreamCommit": UPSTREAM_COMMIT,
        "license": "SIL OFL 1.1",
        "licenseSource": f"https://raw.githubusercontent.com/CyanoHao/Resource-Han-Rounded/{UPSTREAM_COMMIT}/LICENSE.txt",
        "licenseSha256": LICENSE_SHA256,
        "sourceNames": original_names,
        "tools": {"fonttools": fonttools_version, "brotli": brotli.__version__},
        "commonSet": "GB2312 level 1",
        "commonCharacters": len(common),
        "requestedCharacters": len(requested),
        "coveredRequestedCharacters": len(requested & covered),
        "fallbackCodepoints": [f"U+{code:04X}" for code in sorted(requested - covered)],
        "fonts": [{"file": target.name, "bytes": target.stat().st_size, "sha256": digest(target), "names": bundled_names}],
    }
    MANIFEST.parent.mkdir(parents=True, exist_ok=True)
    MANIFEST.write_text(json.dumps(manifest, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    verify(common, requested, manifest)


if __name__ == "__main__":
    main()
