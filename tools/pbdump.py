"""Schema-less protobuf wire-format reader. Usage: python -I pbdump.py <raw.pb> [max_top_fields]"""
import sys


def varint(b, i):
    n = shift = 0
    while True:
        c = b[i]
        i += 1
        n |= (c & 0x7F) << shift
        shift += 7
        if c < 0x80:
            return n, i


def fields(b):
    """Yield (field_no, wire_type, value, start, end) for one message; raises on malformed input."""
    i = 0
    while i < len(b):
        start = i
        key, i = varint(b, i)
        no, wt = key >> 3, key & 7
        if no == 0:
            raise ValueError("field 0")
        if wt == 0:
            v, i = varint(b, i)
        elif wt == 2:
            ln, i = varint(b, i)
            if i + ln > len(b):
                raise ValueError("overrun")
            v = b[i : i + ln]
            i += ln
        elif wt == 1:
            v = b[i : i + 8]
            i += 8
        elif wt == 5:
            v = b[i : i + 4]
            i += 4
        else:
            raise ValueError(f"wire type {wt}")
        yield no, wt, v, start, i


def parse(b):
    return list(fields(b))


def looks_message(v):
    try:
        f = parse(v)
        return bool(f)
    except (ValueError, IndexError):
        return False


def show(b, depth=0, limit=None):
    for n, (no, wt, v, *_ ) in enumerate(fields(b)):
        if limit is not None and n >= limit:
            print("  " * depth + "...")
            return
        pad = "  " * depth
        if wt == 2:
            try:
                s = v.decode("utf-8")
                printable = s.isprintable()
            except UnicodeDecodeError:
                printable = False
            if printable and not (len(v) > 2 and looks_message(v) and not s.isascii()):
                print(f"{pad}{no}: {s!r}")
                continue
            if looks_message(v):
                print(f"{pad}{no}: {{")
                show(v, depth + 1)
                print(f"{pad}}}")
            else:
                print(f"{pad}{no}: <{len(v)} bytes>")
        else:
            print(f"{pad}{no}: {v if wt == 0 else v.hex()}")


if __name__ == "__main__":
    data = open(sys.argv[1], "rb").read()
    show(data, limit=int(sys.argv[2]) if len(sys.argv) > 2 else None)
