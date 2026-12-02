"""Report characters used in UI string literals that TF2 Build cannot draw."""
import re
from fontTools.ttLib import TTFont

font = TTFont("assets/tf2build-fixed.ttf")
cmap = font.getBestCmap()

src = open("src/ui.rs", encoding="utf-8").read()
missing = {}
for m in re.finditer(r'"((?:[^"\\]|\\.)*)"', src):
    text = m.group(1)
    line = src[: m.start()].count("\n") + 1
    for ch in text:
        if ord(ch) < 128:
            continue
        if ord(ch) not in cmap:
            missing.setdefault(ch, []).append((line, text[:60]))

for ch, hits in sorted(missing.items()):
    print(f"U+{ord(ch):04X} {ch!r}  used {len(hits)}x")
    for line, text in hits[:4]:
        print(f"    line {line}: {text}")
