#!/usr/bin/env python3
"""Windows 실행 파일에 넣는 아이콘을 묶는다 — packaging/branding/nexa-link.ico.

그림의 원본은 창의 아이콘 코드(crates/nlink-ui/src/tray.rs)다. 그림을 바꿨으면:

    D=$(mktemp -d -t nlink-ico) && (cd crates/nlink-ui && NLINK_UI_ICON="$D" cargo test brand_icon) \\
      ; python3 scripts/make-ico.py "$D" packaging/branding/nexa-link.ico && rm -rf "$D"

장은 PNG로 넣는다(형제 nexa-sql의 .ico와 같은 틀: 16 · 24 · 32 · 48 · 256). 표준 라이브러리만 쓴다.
"""
import struct
import sys
import zlib

SIDES = [16, 24, 32, 48, 256]


def chunk(kind: bytes, body: bytes) -> bytes:
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", zlib.crc32(kind + body))


def png(side: int, rgba: bytes) -> bytes:
    assert len(rgba) == side * side * 4, f"{side}: {len(rgba)} bytes"
    rows = b"".join(b"\0" + rgba[y * side * 4:(y + 1) * side * 4] for y in range(side))
    head = struct.pack(">IIBBBBB", side, side, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", head)
            + chunk(b"IDAT", zlib.compress(rows, 9)) + chunk(b"IEND", b""))


def main() -> int:
    if len(sys.argv) != 3:
        print("usage: make-ico.py <frames dir> <out.ico>", file=sys.stderr)
        return 2
    frames = [png(s, open(f"{sys.argv[1]}/icon-{s}.rgba", "rb").read()) for s in SIDES]
    out = struct.pack("<HHH", 0, 1, len(frames))
    at = 6 + 16 * len(frames)
    for side, body in zip(SIDES, frames):
        out += struct.pack("<BBBBHHII", side % 256, side % 256, 0, 0, 1, 32, len(body), at)
        at += len(body)
    open(sys.argv[2], "wb").write(out + b"".join(frames))
    print(f"★ ICO OK {sys.argv[2]} {at} bytes")
    return 0


if __name__ == "__main__":
    sys.exit(main())
