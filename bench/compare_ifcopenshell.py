#!/usr/bin/env python3
"""Times plumb and IfcOpenShell on the same IFC files and compares their answers.

    python3 compare_ifcopenshell.py --plumb PATH/TO/plumb [--runs 5] [--json OUT.json] MODEL.ifc ...

Run it with a Python that has IfcOpenShell (pip install ifcopenshell numpy). Every measurement is
a new process, so opening the file is always included. The four jobs:

  open      open the file and count the elements of each type
  property  list the elements whose Pset_WallCommon.IsExternal is true
  geometry  build the triangles of every element (plumb: `info`, which needs them for the bounds)
  clash     find every pair of elements that intersect or touch

IfcOpenShell is used in the fastest way found that gives a shape to every element: the geometry
iterator with one thread per core and the `hybrid-cgal-simple-opencascade` kernel, and its own clash
engine with the triangle BVH backend. On the 33 MB sample, `cgal-simple` alone was about 20% faster
but left every element with an opening without triangles, `cgal` took ten times as long, and the
default kernel, OpenCASCADE, was stopped for lack of memory at 2.8 GB. Both programs cut openings
out of walls and slabs.

plumb leaves out pairs that belong together, and IfcOpenShell reports them: a door and the wall it
sits in, a pipe and the fitting that the file joins it to, a floor and its finish, an element and its
own parts. The last
column counts those pairs separately, by what IfcOpenShell reads in the file. For the geometry job
it says whether both programs find the same bounding box of the whole model; that takes one more
run, which is not timed. With --json, the file also names the pairs that only one of the two reports,
by GlobalId. Wall time is the median of the runs. Memory is the largest resident set of
the process.
"""
import argparse
import json
import math
import os
import platform
import statistics
import subprocess
import sys
import tempfile
import time

JOBS = ("open", "property", "geometry", "clash")
KERNEL = "hybrid-cgal-simple-opencascade"


def elements(f):
    """What plumb calls elements: products that are not spatial elements, openings or ports."""
    return [p for p in f.by_type("IfcProduct")
            if not any(p.is_a(t) for t in ("IfcSpatialElement", "IfcFeatureElementSubtraction", "IfcPort"))]


def together(f):
    """Pairs of elements that belong together, by GlobalId: what the file fills, joins or aggregates."""
    pairs = set()

    def add(a, b):
        if a is not None and b is not None and a != b:
            pairs.add(tuple(sorted((a.GlobalId, b.GlobalId))))

    host = {v.RelatedOpeningElement: v.RelatingBuildingElement for v in f.by_type("IfcRelVoidsElement")}
    for r in f.by_type("IfcRelFillsElement"):
        add(r.RelatedBuildingElement, host.get(r.RelatingOpeningElement))
    owner = {}
    for r in f.by_type("IfcRelConnectsPortToElement"):
        owner.setdefault(r.RelatingPort, r.RelatedElement)
    if f.schema != "IFC2X3":
        for r in f.by_type("IfcRelNests"):
            for port in r.RelatedObjects:
                if port.is_a("IfcPort"):
                    owner.setdefault(port, r.RelatingObject)
    for r in f.by_type("IfcRelConnectsPorts"):
        add(owner.get(r.RelatingPort), owner.get(r.RelatedPort))
    for r in f.by_type("IfcRelConnectsElements"):
        add(r.RelatingElement, r.RelatedElement)
    for r in f.by_type("IfcRelCoversBldgElements"):
        for covering in r.RelatedCoverings:
            add(r.RelatingBuildingElement, covering)
    parts = {}
    for r in f.by_type("IfcRelAggregates"):
        parts.setdefault(r.RelatingObject, []).extend(r.RelatedObjects)
    for whole in parts:
        level, seen = list(parts[whole]), {whole}
        while level:
            part = level.pop()
            if part not in seen:
                seen.add(part)
                add(whole, part)
                level.extend(parts.get(part, ()))
    return pairs


def ifcopenshell_job(job, path):
    import ifcopenshell
    import ifcopenshell.geom
    import ifcopenshell.util.element as element

    f = ifcopenshell.open(path)
    els = elements(f)
    if job == "open":
        counts = {}
        for e in els:
            counts[e.is_a()] = counts.get(e.is_a(), 0) + 1
        return {"elements": len(els), "types": counts}
    if job == "property":
        return {"ids": sorted(e.GlobalId for e in els
                              if (element.get_psets(e).get("Pset_WallCommon") or {}).get("IsExternal") is True)}
    settings = ifcopenshell.geom.settings()
    settings.set("use-world-coords", True)
    iterator = ifcopenshell.geom.iterator(settings, f, os.cpu_count(), include=els, geometry_library=KERNEL)
    if job == "geometry":
        shapes = triangles = 0
        if iterator.initialize():
            while True:
                shapes += 1
                triangles += len(iterator.get().geometry.faces) // 3
                if not iterator.next():
                    break
        return {"shapes": shapes, "triangles": triangles}
    if job == "bounds":
        low, high = [math.inf] * 3, [-math.inf] * 3
        if iterator.initialize():
            while True:
                verts = iterator.get().geometry.verts
                for k in range(3):
                    low[k] = min(low[k], min(verts[k::3], default=math.inf))
                    high[k] = max(high[k], max(verts[k::3], default=-math.inf))
                if not iterator.next():
                    break
        return {"min": low, "max": high} if low[0] <= high[0] else None
    tree = ifcopenshell.geom.tree(backend="opencascade.trianglebvh")
    tree.add_iterator(iterator)
    pairs = set()
    for c in tree.clash_collision_many(els, els, allow_touching=True):
        a, b = c.a.get_argument(0), c.b.get_argument(0)
        if a != b:
            pairs.add(tuple(sorted((a, b))))
    return {"pairs": sorted(pairs), "together": sorted(pairs & together(f))}


def plumb_job(job, plumb, path):
    commands = {
        "open": ["info", path, "--json"],
        "property": ["search", path, "--prop", "Pset_WallCommon.IsExternal=TRUE", "--json"],
        "geometry": ["info", path, "--json"],
        "clash": ["clash", path, "--json"],
    }
    return [plumb] + commands[job]


def plumb_answer(job, text):
    d = json.loads(text)
    if job == "open":
        return {"elements": d["elements"], "types": dict(d["counts_by_type"])}
    if job == "property":
        return {"ids": sorted(e["global_id"] for e in d["elements"])}
    if job == "geometry":
        return {"bounds": d["bounds"]}
    return {"pairs": sorted({tuple(sorted((c["a"]["global_id"], c["b"]["global_id"]))) for c in d["clashes"]})}


def measure(command):
    """Wall time in seconds, peak memory in MB and standard output of one new process."""
    with tempfile.TemporaryFile() as out:
        start = time.perf_counter()
        process = subprocess.Popen(command, stdout=out)
        _, status, usage = os.wait4(process.pid, 0)
        wall = time.perf_counter() - start
        code = os.waitstatus_to_exitcode(status)
        if code < 0:
            raise SystemExit(f"{command[:4]} was killed by signal {-code}")
        if code != 0:
            raise SystemExit(f"{command[:4]} failed with exit status {code}")
        out.seek(0)
        return wall, usage.ru_maxrss / 1024, out.read().decode("utf-8")


def compare(job, a, b):
    """One line on whether the two answers agree."""
    if job == "open":
        return "same counts of every type" if a == b else f"{a['elements']} and {b['elements']} elements"
    if job == "property":
        return f"the same {len(a['ids'])} elements" if a == b else f"{len(a['ids'])} and {len(b['ids'])} elements"
    if job == "geometry":
        return f"{same_box(a['bounds'], b['bounds'])}; {b['shapes']} shapes, {b['triangles']} triangles (IfcOpenShell)"
    x, y, own = ({tuple(p) for p in s} for s in (a["pairs"], b["pairs"], b["together"]))
    line = f"{len(x)} and {len(y)} pairs, {len(x & y)} in both"
    if y - x:
        line += f"; of the {len(y - x)} only IfcOpenShell has, {len((y - x) & own)} belong together"
    return line


def same_box(p, i):
    """Whether the two bounding boxes, in metres, agree to a millimetre."""
    if p is None or i is None:
        return "no shapes in either" if p is i else "only one of them has shapes"
    gap = max(abs(x - y) for x, y in zip(p["min"] + p["max"], i["min"] + i["max"]))
    return "the same bounding box to a millimetre" if gap < 0.001001 else f"bounding boxes differ by {gap * 1000:.1f} mm"


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--worker":
        json.dump(ifcopenshell_job(sys.argv[2], sys.argv[3]), sys.stdout)
        return
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    parser.add_argument("models", nargs="+")
    parser.add_argument("--plumb", required=True)
    parser.add_argument("--runs", type=int, default=5)
    parser.add_argument("--json")
    args = parser.parse_args()
    import ifcopenshell
    version = subprocess.run([args.plumb, "--version"], capture_output=True, text=True, check=True).stdout.strip()
    cpu = next((l.split(":")[1].strip() for l in open("/proc/cpuinfo") if l.startswith("model name")), "") \
        if os.path.exists("/proc/cpuinfo") else platform.processor()
    print(f"{version}, IfcOpenShell {ifcopenshell.version}, Python {platform.python_version()}, "
          f"{os.cpu_count()} cores ({cpu}), median of {args.runs} runs\n")
    results = []
    print("| Model | Job | plumb | IfcOpenShell | Faster | plumb memory | IfcOpenShell memory | Answers (plumb and IfcOpenShell) |")
    print("|---|---|---|---|---|---|---|---|")
    for model in args.models:
        size = os.path.getsize(model) / 1e6
        for job in JOBS:
            rows = {}
            for tool in ("plumb", "ifcopenshell"):
                command = plumb_job(job, args.plumb, model) if tool == "plumb" else \
                    [sys.executable, "-I", os.path.abspath(__file__), "--worker", job, model]
                runs = [measure(command) for _ in range(args.runs)]
                rows[tool] = {
                    "wall_s": [r[0] for r in runs], "median_s": statistics.median(r[0] for r in runs),
                    "peak_mb": max(r[1] for r in runs),
                    "answer": plumb_answer(job, runs[-1][2]) if tool == "plumb" else json.loads(runs[-1][2]),
                }
            if job == "geometry":
                worker = [sys.executable, "-I", os.path.abspath(__file__), "--worker", "bounds", model]
                rows["ifcopenshell"]["answer"]["bounds"] = json.loads(measure(worker)[2])
            p, i = rows["plumb"], rows["ifcopenshell"]
            a, b = p.pop("answer"), i.pop("answer")
            note, extra = compare(job, a, b), {}
            if job == "clash":
                x, y, own = ({tuple(pair) for pair in s} for s in (a["pairs"], b["pairs"], b["together"]))
                extra = {"only_plumb": sorted(x - y), "only_ifcopenshell": sorted(y - x - own)}
            print(f"| {os.path.basename(model)} ({size:.0f} MB) | {job} | {p['median_s']:.2f} s | {i['median_s']:.2f} s | "
                  f"{i['median_s'] / p['median_s']:.1f}x | {p['peak_mb']:.0f} MB | {i['peak_mb']:.0f} MB | {note} |", flush=True)
            results.append({"model": os.path.basename(model), "mb": size, "job": job, "answers": note, **extra, **rows})
    if args.json:
        with open(args.json, "w", encoding="utf-8") as out:
            json.dump({"plumb": version, "ifcopenshell": ifcopenshell.version, "cores": os.cpu_count(),
                       "cpu": cpu, "runs": args.runs, "results": results}, out, indent=1)


if __name__ == "__main__":
    main()
