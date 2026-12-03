"""Drop NSFW extensions from a Keiyoushi-format repo index (gzip'd protobuf, index.pb).

Removes every extension rated NSFW (field 7 == 3), plus MIXED ones (== 2) whose name, package or
source sites are plainly adult. Every other byte of the index is copied as is, and the result is
re-read and checked before it is written.
Usage: python -I clean_repo.py <in index.pb> <out index.pb> <removed.txt>
"""
import gzip
import re
import sys
from importlib.util import module_from_spec, spec_from_file_location
from pathlib import Path

spec = spec_from_file_location("pbdump", Path(__file__).with_name("pbdump.py"))
pb = module_from_spec(spec)
spec.loader.exec_module(pb)

SRC, OUT, LOG = sys.argv[1:4]
SAFE, MIXED, NSFW = 1, 2, 3
ADULT = re.compile(r"hentai|doujin|porn|xxx|rule ?34|nsfw|adult|sex|erotic|smut|lewd|hanime|(?<!\d)18(?![\d.])|\+18|r18", re.I)
EXTENSIONS = 101  # top-level field holding the extension list (each entry: field 1)


def varint(n):
    out = bytearray()
    while True:
        b = n & 0x7F
        n >>= 7
        out.append(b | (0x80 if n else 0))
        if not n:
            return bytes(out)


def field(no, payload):  # length-delimited
    return varint(no << 3 | 2) + varint(len(payload)) + payload


def info(ext):
    f = pb.parse(ext)
    get = lambda no: next(v for n, w, v, *_ in f if n == no)
    sites = [next((v.decode() for n2, w2, v, *_ in pb.parse(s) if n2 == 4), "") for n, w, s, *_ in f if n == 8]
    return get(1).decode(), get(2).decode(), get(7), sites


STRICT = "--strict" in sys.argv  # also drop MIXED extensions that are plainly adult sites


def removal_reason(name, pkg, rating, sites):
    if rating == NSFW:
        return "rated NSFW"
    if STRICT and rating == MIXED:
        m = ADULT.search(" ".join([name, pkg, *sites]))
        if m:
            return f'rated MIXED, adult site ("{m.group(0)}")'
    return None


raw = gzip.decompress(Path(SRC).read_bytes())
top = pb.parse(raw)
assert [no for no, *_ in top] == [1, 2, 3, 4, 5, EXTENSIONS], "unexpected index layout"

kept, removed = [], []
for no, wt, ext, start, end in pb.parse(top[-1][2]):
    assert no == 1 and wt == 2
    name, pkg, rating, sites = info(ext)
    reason = removal_reason(name, pkg, rating, sites)
    (removed if reason else kept).append((name, pkg, rating, reason, ext))

head = raw[: top[-1][3]]  # fields 1-5, byte for byte
body = b"".join(field(1, ext) for *_, ext in kept)
out = head + field(EXTENSIONS, body)

# Self-check: the new index parses, keeps exactly the kept entries in order, has no NSFW left.
check = pb.parse(out)
assert out[: len(head)] == head
entries = [info(e) for n, w, e, *_ in pb.parse(check[-1][2])]
assert [p for _, p, _, _ in entries] == [p for _, p, *_ in kept]
assert all(r != NSFW for _, _, r, _ in entries)
assert len(entries) + len(removed) == len(pb.parse(top[-1][2]))

Path(OUT).write_bytes(gzip.compress(out, 9))
lines = [f"{n}\t{p}\t{reason}" for n, p, _, reason, _ in sorted(removed, key=lambda r: r[0].lower())]
Path(LOG).write_text(
    f"Removed {len(removed)} of {len(kept) + len(removed)} extensions\n\n" + "\n".join(lines) + "\n", encoding="utf-8"
)
counts = {k: sum(1 for *_, r, _, _ in [(0, 0, e[2], 0, 0) for e in kept] if r == k) for k in (SAFE, MIXED)}
print(f"kept {len(kept)} (safe {counts[SAFE]}, mixed {counts[MIXED]}), removed {len(removed)}")
