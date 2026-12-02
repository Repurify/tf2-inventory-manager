"""Stamp assets/icon.ico into the built exe's resource section.

Rust's own icon (egui with_icon) only sets the window/taskbar icon at runtime; Windows
Explorer reads the PE resource, which needs rc.exe or windres - neither is installed here.
The Win32 resource API can add the icon group to an already-linked exe, so this runs after
every build.

usage: python3 tools/stamp_icon.py [path-to-exe ...]
"""

import ctypes
import ctypes.wintypes as wt
import struct
import sys
from pathlib import Path

RT_ICON = 3
RT_GROUP_ICON = 14
LOAD_LIBRARY_AS_DATAFILE = 0x00000002


def read_ico(path):
    """-> [(width, height, bpp, payload)] in file order."""
    data = Path(path).read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", data, 0)
    if reserved != 0 or kind != 1:
        raise SystemExit("not an .ico file")
    images = []
    for i in range(count):
        w, h, colors, res, planes, bpp, size, off = struct.unpack_from("<BBBBHHII", data, 6 + i * 16)
        images.append((w or 256, h or 256, bpp, data[off:off + size]))
    return images


def group_icon(images):
    """GRPICONDIR: the header Explorer uses to pick a size."""
    out = struct.pack("<HHH", 0, 1, len(images))
    for i, (w, h, bpp, payload) in enumerate(images):
        colors = 0
        out += struct.pack(
            "<BBBBHHIH", w if w < 256 else 0, h if h < 256 else 0, colors, 0,
            1, bpp, len(payload), i + 1,
        )
    return out


def stamp(exe, ico):
    images = read_ico(ico)
    group = group_icon(images)
    k32 = ctypes.WinDLL("kernel32", use_last_error=True)
    k32.BeginUpdateResourceW.restype = wt.HANDLE
    k32.BeginUpdateResourceW.argtypes = [wt.LPCWSTR, wt.BOOL]
    k32.EndUpdateResourceW.argtypes = [wt.HANDLE, wt.BOOL]
    k32.EndUpdateResourceW.restype = wt.BOOL

    handle = k32.BeginUpdateResourceW(str(exe), False)
    if not handle:
        raise SystemExit(f"BeginUpdateResource failed: {ctypes.get_last_error()}")

    k32.UpdateResourceW.argtypes = [
        wt.HANDLE, wt.LPCWSTR, wt.LPCWSTR, wt.WORD, ctypes.c_void_p, wt.DWORD
    ]
    k32.UpdateResourceW.restype = wt.BOOL

    def atom(n):
        # MAKEINTRESOURCE: an integer standing in for a string pointer
        return ctypes.cast(ctypes.c_void_p(n), wt.LPCWSTR)

    def put(res_type, res_id, payload):
        buf = ctypes.create_string_buffer(payload, len(payload))
        ok = k32.UpdateResourceW(
            handle, atom(res_type), atom(res_id), 0, buf, len(payload)
        )
        if not ok:
            raise SystemExit(
                f"UpdateResource failed for {res_type}/{res_id}: {ctypes.get_last_error()}"
            )

    for i, (_, _, _, payload) in enumerate(images):
        put(RT_ICON, i + 1, payload)
    put(RT_GROUP_ICON, 1, group)

    if not k32.EndUpdateResourceW(handle, False):
        raise SystemExit(f"EndUpdateResource failed: {ctypes.get_last_error()}")
    print(f"stamped {len(images)} icon images into {exe}")


if __name__ == "__main__":
    here = Path(__file__).resolve().parent.parent
    icon = here / "assets" / "icon.ico"
    targets = [Path(p) for p in sys.argv[1:]] or [here / "app" / "target" / "release" / "tf2-sorter.exe"]
    for t in targets:
        if not t.exists():
            print(f"skip (missing): {t}")
            continue
        stamp(t, icon)
