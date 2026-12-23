"""Attach the Windows resources from tools/release.sh to fresh, unsigned Rust GNU builds.

Run from the Victus project root, after generating assets/VictusPointerGuard.ico.
The source binary is never changed. Only the explicitly named output copy is written.
"""
import argparse
import ctypes as ct
import os
from pathlib import Path
import shutil
from struct import pack, unpack_from
import tempfile


LANG = 0x0409
PRODUCT = "Victus Pointer Guard"


def wide(text):
    return (text + "\x00").encode("utf-16-le")


def aligned(data):
    return data + bytes(-len(data) % 4)


def block(name, value=b"", children=(), text=True):
    # VERSIONINFO lengths count characters for strings and bytes for binary fields.
    data = aligned(pack("<HHH", 0, len(value) // (2 if text else 1), int(text)) + wide(name)) + value
    for child in children:
        data = aligned(data) + child
    return pack("<H", len(data)) + data[2:]


def version_info(kind, version):
    major, minor, patch = map(int, version.split("."))
    if not all(0 <= n <= 65535 for n in (major, minor, patch)):
        raise ValueError("invalid release version")
    description, original = {
        "program": (PRODUCT + " - Control Center", "VictusPointerGuardV11.exe"),
        "uninstall": (PRODUCT + " Uninstaller", "Uninstall.exe"),
        "setup": (PRODUCT + " Setup", f"VictusPointerGuardV{major}_{minor}_{patch}_Setup.exe"),
    }[kind]
    fields = {
        "CompanyName": PRODUCT,
        "FileDescription": description,
        "FileVersion": version,
        "OriginalFilename": original,
        "ProductName": PRODUCT,
        "ProductVersion": version,
    }
    strings = block("040904B0", children=[block(key, wide(val)) for key, val in fields.items()])
    translation = block("Translation", pack("<HH", LANG, 1200), text=False)
    ms, ls = (major << 16) | minor, patch << 16
    fixed = pack("<13I", 0xFEEF04BD, 0x10000, ms, ls, ms, ls, 0x3F, 0, 0x40004, 1, 0, 0, 0)
    return block("VS_VERSION_INFO", fixed, [
        block("StringFileInfo", children=[strings]),
        block("VarFileInfo", children=[translation]),
    ], text=False)


def resources(args):
    ico = args.icon.read_bytes()
    reserved, kind, count = unpack_from("<HHH", ico)
    if (reserved, kind) != (0, 1) or not 1 <= count <= 256:
        raise ValueError("expected an ICO file")
    result = {}
    group = ico[:6]
    for i in range(count):
        pos = 6 + i * 16
        size, offset = unpack_from("<II", ico, pos + 8)
        if not size or offset < 6 + count * 16 or offset + size > len(ico):
            raise ValueError("invalid image offset in ICO")
        result[3, i + 1] = ico[offset:offset + size]
        group += ico[pos:pos + 12] + pack("<H", i + 1)
    result[14, 1] = group
    result[16, 1] = version_info(args.kind, args.version)
    result[24, 1] = args.manifest.read_bytes()
    if not result[24, 1]:
        raise ValueError("empty manifest")
    return result


def pe_offset(data):
    pe = unpack_from("<I", data, 0x3c)[0]
    if (data[:2] != b"MZ" or data[pe:pe + 6] != b"PE\0\0\x64\x86"
            or unpack_from("<H", data, pe + 24)[0] != 0x20B):
        raise ValueError("expected a 64-bit Windows x86-64 executable")
    if any(unpack_from("<II", data, pe + 24 + 112 + 4 * 8)):
        raise ValueError("cannot add resources to a signed executable")
    if any(unpack_from("<II", data, pe + 24 + 112 + 6 * 8)):
        raise ValueError("expected a release binary without a debug directory")
    return pe


def attach(path, entries):
    kernel = ct.WinDLL("kernel32", use_last_error=True)
    begin = kernel.BeginUpdateResourceW
    begin.argtypes = [ct.c_wchar_p, ct.c_int]
    begin.restype = ct.c_void_p
    update = kernel.UpdateResourceW
    update.argtypes = [ct.c_void_p] * 3 + [ct.c_uint16, ct.c_char_p, ct.c_uint32]
    end = kernel.EndUpdateResourceW
    end.argtypes = [ct.c_void_p, ct.c_int]
    handle = begin(str(path), False)
    if not handle:
        raise ct.WinError(ct.get_last_error())
    try:
        for (rtype, name), payload in entries.items():
            if not update(handle, rtype, name, LANG, payload, len(payload)):
                raise ct.WinError(ct.get_last_error())
    except BaseException:
        end(handle, True)
        raise
    if not end(handle, False):
        raise ct.WinError(ct.get_last_error())


def verify(data, entries):
    # Walk the file's PE directories as bytes. Do not run or load the executable.
    pe = pe_offset(data)
    nsections = unpack_from("<H", data, pe + 6)[0]
    start = pe + 24 + unpack_from("<H", data, pe + 20)[0]

    def offset(rva):
        for i in range(nsections):
            va, size, raw = unpack_from("<III", data, start + i * 40 + 12)
            if va <= rva < va + size:
                return raw + rva - va
        raise ValueError(f"unmapped RVA {rva:#x}")

    base = offset(unpack_from("<I", data, pe + 24 + 112 + 2 * 8)[0])

    def lookup(folder, key, directory):
        count = sum(unpack_from("<HH", data, folder + 12))
        for i in range(count):
            ident, link = unpack_from("<II", data, folder + 16 + 8 * i)
            if ident == key and bool(link >> 31) == directory:
                return base + (link & 0x7FFFFFFF)
        raise ValueError(f"missing resource component {key}")

    for (rtype, name), payload in entries.items():
        record = lookup(lookup(lookup(base, rtype, True), name, True), LANG, False)
        rva, size = unpack_from("<II", data, record)
        pos = offset(rva)
        if data[pos:pos + size] != payload:
            raise ValueError(f"resource mismatch type={rtype} id={name}")
    return pe


def checksum(data):
    calc = ct.WinDLL("imagehlp").CheckSumMappedFile
    calc.argtypes = [ct.c_char_p, ct.c_uint32, ct.POINTER(ct.c_uint32), ct.POINTER(ct.c_uint32)]
    calc.restype = ct.c_void_p
    stored, actual = ct.c_uint32(), ct.c_uint32()
    if not calc(data, len(data), ct.byref(stored), ct.byref(actual)):
        raise ValueError("could not compute PE checksum")
    return stored.value, actual.value


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("kind", choices=["program", "uninstall", "setup"])
    parser.add_argument("source", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--version", default="15.2.0")
    parser.add_argument("--icon", type=Path, default=Path("assets/VictusPointerGuard.ico"))
    parser.add_argument("--manifest", type=Path, default=Path("assets/app.manifest"))
    args = parser.parse_args()
    source = args.source.resolve(strict=True)
    output = args.output.absolute()
    if output.suffix.lower() != ".exe" or output.resolve() == source or output.is_symlink():
        parser.error("select a separate output .exe file")
    entries = resources(args)
    header = source.read_bytes()
    pe = pe_offset(header)
    if any(unpack_from("<II", header, pe + 24 + 112 + 2 * 8)):
        raise ValueError("expected a fresh build without any embedded resources")
    del header
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output.parent) as temp:
        path = Path(temp) / output.name
        shutil.copyfile(source, path)
        attach(path, entries)
        pe = verify(path.read_bytes(), entries)
        # GNU ld sets a checksum. Recompute it after normalizing the COFF timestamp.
        with path.open("r+b") as f:
            f.seek(pe + 8)
            f.write(bytes(4))
            f.seek(pe + 24 + 64)
            f.write(bytes(4))
            f.seek(0)
            value = checksum(f.read())[1]
            f.seek(pe + 24 + 64)
            f.write(pack("<I", value))
        data = path.read_bytes()
        verify(data, entries)
        if checksum(data) != (value, value):
            raise ValueError("PE checksum mismatch")
        os.replace(path, output)
    print(f"Verified {output.name} | {args.version} | {len(entries) - 3} icons | manifest | checksum {value:#x}")


if __name__ == "__main__":
    main()
