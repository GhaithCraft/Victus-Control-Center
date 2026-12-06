"""Set a PE file's COFF TimeDateStamp to 0 so identical sources give identical binaries.
Refuses files whose optional-header CheckSum is set (it would no longer match) and files
with a debug directory (which carries its own timestamps)."""
import struct, sys

def main(path):
    b = bytearray(open(path, "rb").read())
    if b[:2] != b"MZ":
        sys.exit("not an MZ file")
    pe = struct.unpack_from("<I", b, 0x3C)[0]
    if b[pe:pe + 4] != b"PE\0\0":
        sys.exit("not a PE file")
    coff, opt = pe + 4, pe + 24
    magic = struct.unpack_from("<H", b, opt)[0]
    if magic != 0x20B:
        sys.exit("not PE32+")
    checksum = struct.unpack_from("<I", b, opt + 64)[0]
    debug_rva, debug_size = struct.unpack_from("<II", b, opt + 112 + 6 * 8)
    if checksum:
        sys.exit("CheckSum is set (0x%x); refusing" % checksum)
    if debug_rva or debug_size:
        sys.exit("debug directory present; refusing")
    old = struct.unpack_from("<I", b, coff + 4)[0]
    struct.pack_into("<I", b, coff + 4, 0)
    open(path, "wb").write(b)
    print("%s: TimeDateStamp 0x%08x -> 0" % (path, old))

main(sys.argv[1])
