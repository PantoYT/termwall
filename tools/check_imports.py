"""Fails when a program needs a DLL that a fresh Windows doesn't have.

    python tools/check_imports.py build/stage/termwall.exe build/stage/termwallw.exe

termwall 3.0 to 3.1.1 needed VCRUNTIME140.dll, which comes with the Visual C++ redistributable:
nearly every developer's PC and every GitHub runner has it, a fresh Windows doesn't. So this
doesn't look whether a DLL is on this machine. Every import, delay-loaded ones included, has to be
on the list below (parts of Windows 10 and 11) or sit next to the program. A new one that is part of
Windows is added to the list by hand, knowingly.
"""

from __future__ import annotations

import struct
import sys
from pathlib import Path

# always there on Windows 10 1809 and later, 64-bit
WINDOWS = {
    "advapi32", "bcrypt", "bcryptprimitives", "combase", "comctl32", "comdlg32", "crypt32", "d3d11",
    "dcomp", "dwmapi", "dxgi", "gdi32", "gdiplus", "imm32", "iphlpapi", "kernel32", "kernelbase",
    "mpr", "msimg32", "msvcrt", "ncrypt", "netapi32", "ntdll", "ole32", "oleaut32", "pdh",
    "powrprof", "propsys", "psapi", "rpcrt4", "secur32", "setupapi", "shcore", "shell32", "shlwapi",
    "user32", "userenv", "uxtheme", "version", "windowscodecs", "winhttp", "winmm", "winspool.drv",
    "ws2_32", "wtsapi32",
}
# sets of functions Windows maps to its own DLLs; api-ms-win-crt-* is the C library that is part of it
WINDOWS_SETS = ("api-ms-win-", "ext-ms-win-")


def imports(path: Path) -> list[str]:
    """The DLL names in a PE file's import and delay-import tables, lowercase."""
    data = path.read_bytes()
    pe = struct.unpack_from("<I", data, 0x3C)[0]
    if data[:2] != b"MZ" or data[pe:pe + 4] != b"PE\0\0":
        raise ValueError(f"{path} is not a Windows program")
    sections, opt_size = struct.unpack_from("<H", data, pe + 6)[0], struct.unpack_from("<H", data, pe + 20)[0]
    opt = pe + 24
    directories = opt + {0x10B: 96, 0x20B: 112}[struct.unpack_from("<H", data, opt)[0]]
    table = [struct.unpack_from("<IIII", data, opt + opt_size + 40 * i + 8) for i in range(sections)]

    def offset(rva: int) -> int:
        for vsize, va, rsize, raw in table:
            if va <= rva < va + max(vsize, rsize):
                return rva - va + raw
        raise ValueError(f"{path}: address {rva:#x} is in no section")

    def text(rva: int) -> str:
        at = offset(rva)
        return data[at:data.index(b"\0", at)].decode("ascii").lower()

    names = []
    # (directory, size of an entry, where the name's address is in it)
    for index, size, name_at in ((1, 20, 12), (13, 32, 4)):
        rva = struct.unpack_from("<I", data, directories + 8 * index)[0]
        at = offset(rva) if rva else 0
        while rva and (name := struct.unpack_from("<I", data, at + name_at)[0]):
            names.append(text(name))
            at += size
    return sorted(set(names))


def foreign(path: Path) -> list[str]:
    """The imports that are neither Windows' nor next to the program."""
    beside = {p.name.lower() for p in path.parent.iterdir()}
    return [n for n in imports(path) if n.removesuffix(".dll") not in WINDOWS and not n.startswith(WINDOWS_SETS) and n not in beside]


def main(argv: list[str]) -> int:
    if not argv:
        print(__doc__)
        return 2
    bad = 0
    for arg in argv:
        path = Path(arg)
        missing = foreign(path)
        bad += bool(missing)
        print(f"{path.name}: needs {', '.join(missing)}, which Windows doesn't have" if missing
              else f"{path.name}: {len(imports(path))} DLLs, all of them part of Windows or next to it")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
