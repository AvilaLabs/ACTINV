#!/usr/bin/env python3
"""Write the `actinv-pointwise-index-1` index of a folder of `actinv-pointwise-1` NPZ tables.

    scripts/pointwise_index.py TABLE_DIR URL_BASE OUT.json [--groups fispact-709]
    scripts/pointwise_index.py --selftest

Each table's nuclide, temperature and library come from its own `meta.json`; its size and SHA-256 from its bytes;
its URL is URL_BASE + "/" + file name. Every table must share one temperature and one library. The output is
sorted and byte-stable, so the same tables give the same index.
"""
import hashlib
import json
import sys
import tempfile
import zipfile
from pathlib import Path

FORMAT = "actinv-pointwise-index-1"


def table_meta(path):
    with zipfile.ZipFile(path) as archive:
        return json.loads(archive.read("meta.json"))


def build_index(table_dir, url_base, groups="fispact-709"):
    if not url_base.startswith("https://"):
        raise ValueError("URL_BASE must start with https://")
    tables, temperatures, libraries = {}, set(), set()
    files = sorted(Path(table_dir).glob("*.npz"))
    if not files:
        raise ValueError(f"no .npz tables in {table_dir}")
    for path in files:
        meta = table_meta(path)
        if meta.get("format") != "actinv-pointwise-1":
            raise ValueError(f"{path.name}: not an actinv-pointwise-1 table")
        nuclide = meta["nuclide"]
        if nuclide in tables:
            raise ValueError(f"{path.name}: a second table for {nuclide}")
        data = path.read_bytes()
        temperatures.add(meta["temperature_K"])
        libraries.add(((meta.get("source") or {}).get("library") or {}).get("sha256"))
        tables[nuclide] = {"file": path.name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
                           "url": f"{url_base.rstrip('/')}/{path.name}"}
    if len(temperatures) != 1:
        raise ValueError(f"the tables have {len(temperatures)} temperatures: {sorted(temperatures)}")
    if len(libraries) != 1 or None in libraries:
        raise ValueError(f"the tables do not share one recorded library: {sorted(map(str, libraries))}")
    return {"format": FORMAT, "groups": groups, "temperature_K": temperatures.pop(),
            "library_sha256": libraries.pop(), "tables": dict(sorted(tables.items()))}


def write_index(index, out):
    Path(out).write_text(json.dumps(index, indent=1, sort_keys=False) + "\n")


def selftest():
    def table(folder, name, nuclide, temperature=293.6, library="a" * 64):
        meta = {"format": "actinv-pointwise-1", "nuclide": nuclide, "temperature_K": temperature,
                "source": {"library": {"file": "lib.npz", "sha256": library}}}
        with zipfile.ZipFile(folder / name, "w") as archive:
            archive.writestr("meta.json", json.dumps(meta))
            archive.writestr("energy_eV.npy", b"x")

    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        table(folder, "Fe56.npz", "Fe56")
        table(folder, "Ta180m1.npz", "Ta180m1")
        index = build_index(folder, "https://example.org/data")
        assert list(index["tables"]) == ["Fe56", "Ta180m1"], index
        assert index["tables"]["Fe56"]["url"] == "https://example.org/data/Fe56.npz"
        assert index["temperature_K"] == 293.6 and index["library_sha256"] == "a" * 64
        assert build_index(folder, "https://example.org/data/") == index, "a trailing slash changes nothing"
        for bad in ({"temperature": 600.0}, {"library": "b" * 64}):
            table(folder, "Cr52.npz", "Cr52", **bad)
            try:
                build_index(folder, "https://example.org/data")
            except ValueError:
                pass
            else:
                raise AssertionError(f"mixed tables accepted: {bad}")
        table(folder, "Cr52.npz", "Fe56")
        try:
            build_index(folder, "https://example.org/data")
        except ValueError as error:
            assert "second table" in str(error)
        else:
            raise AssertionError("a duplicate nuclide was accepted")
        try:
            build_index(folder, "http://example.org")
        except ValueError:
            pass
        else:
            raise AssertionError("a plain-http URL base was accepted")
    print("selftest: PASS")


def main(argv):
    if argv == ["--selftest"]:
        selftest()
        return 0
    groups = "fispact-709"
    if "--groups" in argv:
        at = argv.index("--groups")
        groups = argv[at + 1]
        argv = argv[:at] + argv[at + 2:]
    if len(argv) != 3:
        print(__doc__, file=sys.stderr)
        return 2
    table_dir, url_base, out = argv
    index = build_index(table_dir, url_base, groups)
    write_index(index, out)
    print(f"{len(index['tables'])} tables -> {out}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
