"""Repair self-intersecting / overlapping glyph outlines in the TF2 Build font.

The W (and a few other glyphs) is drawn as one contour that crosses itself.
FreeType tolerates that; ab_glyph's scanline rasteriser cancels the overlap at
some pixel sizes, which eats the left stroke of the W. pathops simplifies each
glyph into a clean, non-self-intersecting outline and we drop the (now stale)
TrueType hinting.
"""
import pathops
from fontTools.ttLib import TTFont
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.ttGlyphPen import TTGlyphPen

SRC = "assets/tf2build-clean.ttf"
DST = "assets/tf2build-fixed.ttf"

font = TTFont(SRC)
glyf = font["glyf"]
hmtx = font["hmtx"]
glyph_order = font.getGlyphOrder()
glyph_set = font.getGlyphSet()

changed = []
for name in glyph_order:
    glyph = glyf[name]
    if glyph.numberOfContours == 0:
        continue
    rec = DecomposingRecordingPen(glyph_set)
    glyph.draw(rec, glyf)
    path = pathops.Path()
    rec.replay(path.getPen(glyphSet=glyph_set))
    before = sum(1 for _ in path.segments)
    pathops.simplify(path, fix_winding=True, clockwise=False)
    pen = TTGlyphPen(glyph_set)
    path.draw(pen)
    new = pen.glyph()
    new.recalcBounds(glyf)
    glyf[name] = new
    if before:
        changed.append((name, before, sum(1 for _ in path.segments)))

# hinting programs are gone with the new glyf entries; drop the stale tables
for table in ("fpgm", "prep", "cvt ", "hdmx", "LTSH", "VDMX", "gasp"):
    if table in font:
        del font[table]

font.save(DST)
print(f"wrote {DST}: {len(changed)} glyphs rebuilt")
for name, a, b in changed[:12]:
    print(f"  {name}: {a} -> {b} segments")
