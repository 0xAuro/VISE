#!/usr/bin/env python3
"""Validate a raw GTA VI 1.0.2.1 MoVE v19 network (.mrf).

The layout is the one that consumes every byte of the stock networkdefs
(leftover == 0): 32-byte header, count/array tables, then sizeA's node stream
and an optional sizeB tail. RSC8 wrappers are rejected. NetworkDefStore streams
the file raw.

    py -I scripts/stream-anim/mrf_inspect.py graph.mrf
    py -I scripts/stream-anim/mrf_inspect.py graph.mrf --json
"""

from __future__ import annotations

import argparse
import json
import struct
import sys

MAGIC = b"MoVE"
VERSION = 19
RSC8 = b"RSC8"


class Invalid(Exception):
    pass


def _u32(b, o):
    return struct.unpack_from("<I", b, o)[0]


def parse_mrf(data: bytes) -> dict:
    if len(data) >= 4 and data[:4] == RSC8:
        raise Invalid("file is RSC8; MoVE networks are raw")
    if len(data) < 0x20:
        raise Invalid(f"header truncated ({len(data)} bytes, need 32)")
    if data[:4] != MAGIC:
        raise Invalid(f"magic is {data[:4]!r}, expected MoVE")
    version = _u32(data, 4)
    if version != VERSION:
        raise Invalid(f"version {version} is not {VERSION}")
    name_hash = _u32(data, 0x14)
    size_a = struct.unpack_from("<i", data, 0x18)[0]
    size_b = struct.unpack_from("<i", data, 0x1C)[0]
    o = 0x20

    def need(n, what):
        nonlocal o
        if o + n > len(data):
            raise Invalid(f"truncated {what} at 0x{o:X} (need {n}, file is {len(data)})")
        start = o
        o += n
        return start

    count_a = _u32(data, need(4, "countA"))
    if count_a > 1_000_000:
        raise Invalid(f"countA {count_a} is not plausible")
    arr_a = [_u32(data, need(4, "arrA")) for _ in range(count_a)]
    count_b = _u32(data, need(4, "countB"))
    if count_b > 1_000_000:
        raise Invalid(f"countB {count_b} is not plausible")
    arr_b = [_u32(data, need(4, "arrB")) for _ in range(count_b)]
    field34 = _u32(data, need(4, "field34"))
    count_c = _u32(data, need(4, "countC"))
    if count_c > 1_000_000:
        raise Invalid(f"countC {count_c} is not plausible")
    sigs = []
    for _ in range(count_c):
        sig_hash = _u32(data, need(4, "sig hash"))
        sig_type = data[need(1, "sig type")]
        sigs.append({"hash": sig_hash, "type": sig_type})
    flag41 = data[need(1, "flag41")]
    flag40 = data[need(1, "flag40")]
    word38 = _u32(data, need(4, "word38"))
    word3c = _u32(data, need(4, "word3c"))
    heap_arrays = (count_a + count_b) * 4
    node_bytes = size_a - 12 - heap_arrays
    if node_bytes < 0 or size_b < 0:
        raise Invalid(f"sizeA {size_a} / sizeB {size_b} do not cover the tables")
    if o + node_bytes + size_b > len(data):
        raise Invalid(
            f"truncated node stream at 0x{o:X}: need {node_bytes}+{size_b} bytes, {len(data) - o} remain"
        )
    end = o + node_bytes + size_b
    leftover = len(data) - end
    if leftover != 0:
        raise Invalid(f"leftover {leftover} bytes after the network")
    return {
        "valid": True,
        "errors": [],
        "version": version,
        "name_hash": name_hash,
        "sizeA": size_a,
        "sizeB": size_b,
        "countA": count_a,
        "arrA": arr_a,
        "countB": count_b,
        "arrB": arr_b,
        "field34": field34,
        "countC": count_c,
        "sigs": sigs,
        "flag41": flag41,
        "flag40": flag40,
        "word38": word38,
        "word3c": word3c,
        "node_bytes": node_bytes,
        "leftover": leftover,
    }


def inspect_bytes(data: bytes) -> dict:
    try:
        return parse_mrf(data)
    except (Invalid, struct.error) as exc:
        return {"valid": False, "errors": [str(exc)], "leftover": None}


def format_text(report):
    if not report.get("valid"):
        return "invalid: " + "; ".join(report.get("errors") or ["unknown"])
    sigs = " ".join(f"0x{s['hash']:08X}:{s['type']}" for s in report["sigs"]) or "-"
    arr_a = " ".join(f"0x{v:08X}" for v in report["arrA"]) or "-"
    arr_b = " ".join(f"0x{v:08X}" for v in report["arrB"]) or "-"
    return "\n".join([
        f"MoVE version {report['version']}  name 0x{report['name_hash']:08X}",
        f"sizeA {report['sizeA']}  sizeB {report['sizeB']}  node stream {report['node_bytes']} bytes  leftover {report['leftover']}",
        f"arrA ({report['countA']}) {arr_a}",
        f"arrB ({report['countB']}) {arr_b}",
        f"sigs ({report['countC']}) {sigs}",
    ])


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("path")
    ap.add_argument("--json", action="store_true")
    args = ap.parse_args(argv)
    with open(args.path, "rb") as f:
        data = f.read()
    report = inspect_bytes(data)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        print(format_text(report))
    return 0 if report.get("valid") else 1


if __name__ == "__main__":
    sys.exit(main())
