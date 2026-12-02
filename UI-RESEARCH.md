# UI RESEARCH — recreating the TF2 backpack

All numbers below come from the installed game and Valve's code, not from guesswork.

## 1. Sources inspected

| What | Where |
|---|---|
| Backpack panel layout | `tf2_misc_dir.vpk → resource/ui/econ/backpackpanel.res` (34,892 bytes, extracted to `refs/backpackpanel.res`) |
| Panel layout code | `game/client/econ/backpack_panel.cpp` (4,272 lines, `refs/backpack_panel.cpp`) |
| Quality colours, scheme | `resource/clientscheme.res` |
| Font | `fonts/tf2build.ttf`, shipped with Jengerer's Item Manager |

`backpack_panel.cpp` references `backpack_panel.h` and is included by
`tf_item_inventory.cpp`; the client-side item array lives in
`game/shared/tf/tf_item_inventory.cpp`.

## 2. Layout and dimensions (`backpackpanel.res`)

| Key | Value | Meaning |
|---|---|---|
| `item_backpack_offcenter_x` | `-288` | grid is 576 px wide, centred |
| `item_backpack_xdelta` | `4` | horizontal gap between slots |
| `item_backpack_ydelta` | `3` | vertical gap |
| `item_xpos_offcenter_a` | `-310` | page-bar half width (620) |
| `item_ypos` | `60` | first row's y |
| `item_ydelta` | `80` | row pitch |
| `page_button_y` | `288` | page strip sits directly under the grid |
| `page_button_per_row` | `20` | buttons wrap after 20 |
| `page_button_x_delta` / `y_delta` | `3` / `3` | gaps |
| `page_button_height` | `13` | button height |
| `bgcolor_override` | `46 43 42 255` | panel background |

Derived slot size: `(576 − 9×4) / 10 = 54 px`. Grid = 10 × 5 = 50 slots per page,
which matches `GetNumSlotsPerPage()`.

Seeded in `ui.rs`: `CELL_W = CELL_H = 54`, `GAP = 4`, `ROW_GAP = 3`, `COLS = 10`,
`ROWS = 5`, UI zoom 1.15 for modern displays.

## 3. Page navigation (`CBackpackPanel::PerformLayout`)

```cpp
int iPageBarWidth = 2 * abs( m_iItemBackpackOffcenterX );      // 576
int iPageButtonWidth = ( iPageBarWidth - ( perRow - 1 ) * xDelta ) / perRow;
int iRow = i / perRow, iColumn = i % perRow;
pPage->SetBounds( iStart + iColumn * (width + xDelta),
                  m_iPageButtonYPos + iRow * (height + yDelta), ... );
```

Only `m_nNumActivePages = GetNumPages()` buttons are laid out (`i < m_nNumActivePages`);
the rest stay hidden. Prev/Next are **commented out** in the `.res` — the April 1 2014
patch replaced them with numbered buttons.

Colours come from `SetPageButtonTextColorBasedOnContents()`:

| Page state | Colour |
|---|---|
| empty | `TanDarker` |
| partially full | `170 161 137` |
| full (50/50) | `TanLight` `235 226 202` |
| current page background | `TFOrange` `145 73 59` |

Implemented exactly in `pager()`: buttons are `grid_w` wide overall, 3 px gaps, occupancy
computed per page, current page painted TFOrange.

## 4. Item slots and quality

`clientscheme.res` quality colours (used for the 2 px slot border when rarity is on):

| Quality | RGB |
|---|---|
| Normal | 178 178 178 |
| Genuine | 77 116 85 |
| Vintage | 71 98 145 |
| Unusual | 134 80 172 |
| Unique | **255 215 0** (gold) |
| Community | 112 176 74 |
| Strange | 207 106 50 |
| Haunted | 56 243 171 |
| Collector's | 170 0 0 |
| Paintkit | 250 250 250 |

Border definition: `bordertype scalable_image`, `backpack_rect_color`, `src_corner 24`,
`draw_corner 5`.

## 5. Item icons

`items_game.txt` gives every def an `image_inventory` path; the texture is
`materials/<path>.vtf` inside `tf2_textures_*.vpk`. `icons.rs` decodes those
(VTF 7.4, DXT1/DXT5/BGRA/BGR/RGBA) and caches RGBA in `cache/icons/`.

**Gap:** some defs point at textures Valve never shipped (e.g. `c_mad_milk` exists only
as a model texture). Those fall back to Steam's economy CDN using the `icon_url` from
the public inventory JSON, verified against the VPK with `Vpk::contains()`.

## 6. Fonts

`tf2build.ttf` (255 glyphs, upem 2048) is shipped with JIM. **egui/ab_glyph rejects the
original** because of its `LTSH`/`hdmx`/`VDMX`/`gasp` tables — the app white-screened
until the font was re-saved without them (`assets/tf2build-clean.ttf`, fontTools).
That is the only modification; glyphs are untouched.

## 7. What cannot be reproduced exactly

- **Item panel backgrounds**: TF2 paints slots from `materials/backpack/...` VGUI
  textures with 9-slice borders. We draw flat rects in the sampled colours instead of
  decoding the 9-slice art; the colours match, the corner art does not.
- **Tooltips**: TF2 builds item tooltips from the schema description blocks
  (`CEconItemView::GenerateAttributesDisplayStrings`). We show a compact text tooltip
  with name/class/slot/quality/craftable/tradable, not the full attribute list.
- **Model panels**: TF2 can render 3D item previews; we use the 2D backpack icon.

## 8. How the new features fit

- Two inventories: CURRENT (read-only, from the GC) and PLANNED (local draft), side by
  side at 576 px each; both use the identical TF2 grid.
- Filters/bulk actions live in a bar styled with the same tan-on-dark palette and the
  TF2 font — no rounded cards, no gradients.
- Page strip: one numbered button per owned page (slots ÷ 50), colour-coded by fill.
- Apply: computes a collision-free move list, backs up, sends, re-reads the GC and
  verifies.
