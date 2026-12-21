# plumb

plumb is an open-source Rust toolkit for Revit building models. It opens Revit files (`.rvt`, `.rfa`, `.rte` and `.rft`) without Revit, and it opens IFC files (STEP Part 21) too. It runs hard clash and clearance checks, renders PNG views of a model, applies edits with undo and redo, writes IFC, and serves an open model to Claude through a 4-tool MCP server.

## What it is

Use plumb to check a model without a Revit seat. You can ask which elements clash, or render a quick top, front, right or isometric view to a PNG. A Revit file is read into an IFC4 model in memory, and every other part of plumb works on that model. plumb never writes Revit files. Edits and conversions are saved as IFC.

## Credit

Revit files are read by [rvt-rs](https://github.com/DrunkOnJava/rvt-rs), a clean-room reader released under Apache-2.0. Its Rust crate is `rvt` on crates.io. plumb pins it to exactly version 0.29.0, and only the `plumb-rvt` crate depends on it.

## Build from source

```
cargo build --release -p plumb-cli
```

The binary is `target/release/plumb`. Check that it runs:

```
plumb --version
plumb 0.1.0
```

The version string is the crate version. Every example below uses `plumb` for the binary.

## Quick start

Open the synthetic Revit fixture that ships in this repository:

```
plumb info fixtures/rvt/synthetic-2024.rvt
```

```
file: .../fixtures/rvt/synthetic-2024.rvt
source: Revit 2024, build 20230101_0000(x64), read with rvt-rs 0.29.0
schema: IFC4
entities: 24
elements: 0
spatial: 2
length unit: 1 m per model unit
storeys: 0
types: 0
bounds: none
undo depth: 0, redo depth: 0
```

This fixture has no elements, so it only confirms that the import works.

Now open an IFC file exported from Revit. Here `01.ifc` stands for any such file. (The reference copy used to write this README is not in the repository.)

```
plumb info 01.ifc
```

```
file: .../01.ifc
schema: IFC4
entities: 11760
elements: 235
spatial: 6
length unit: 1 m per model unit
storeys: 4
  01 - Entry Level elevation 0.000 m
  02 - Floor elevation 3.800 m
  03 - Floor elevation 7.600 m
  Roof elevation 11.400 m
types: 5
  IfcBeam 137
  IfcColumn 70
  IfcMember 22
  IfcWall 4
  IfcSlab 2
bounds: min (-21.492, -23.495, 0.000) max (56.673, 30.792, 4.604)
undo depth: 0, redo depth: 0
```

Generate a small model with ducts routed through beams, and check the ducts against the beams:

```
plumb gen -o gen-b.ifc --json
{"beams":93,"columns":60,"doors":3,"ducts":6,"entities":2085,"expected_duct_beam_clashes":9,"slabs":3,"storeys":3,"walls":12}
plumb clash gen-b.ifc --a IfcDuctSegment --b IfcBeam
```

```
set A: 6 element(s); set B: 93 element(s)
clashes: 9 (showing 9)
  #687 IfcDuctSegment 'Duct L1-1' <-> #489 IfcBeam 'B-L1-20'  Hard distance 0.0000 m at (6.000, 3.000, 3.000)
  #687 IfcDuctSegment 'Duct L1-1' <-> #519 IfcBeam 'B-L1-23'  Hard distance 0.0000 m at (12.000, 3.000, 3.000)
  #687 IfcDuctSegment 'Duct L1-1' <-> #549 IfcBeam 'B-L1-26'  Hard distance 0.0000 m at (18.000, 3.000, 3.000)
  #1376 IfcDuctSegment 'Duct L2-1' <-> #1178 IfcBeam 'B-L2-20'  Hard distance 0.0000 m at (6.000, 3.000, 6.500)
  #1376 IfcDuctSegment 'Duct L2-1' <-> #1208 IfcBeam 'B-L2-23'  Hard distance 0.0000 m at (12.000, 3.000, 6.500)
  #1376 IfcDuctSegment 'Duct L2-1' <-> #1238 IfcBeam 'B-L2-26'  Hard distance 0.0000 m at (18.000, 3.000, 6.500)
  #2065 IfcDuctSegment 'Duct L3-1' <-> #1867 IfcBeam 'B-L3-20'  Hard distance 0.0000 m at (6.000, 3.000, 10.000)
  #2065 IfcDuctSegment 'Duct L3-1' <-> #1897 IfcBeam 'B-L3-23'  Hard distance 0.0000 m at (12.000, 3.000, 10.000)
  #2065 IfcDuctSegment 'Duct L3-1' <-> #1927 IfcBeam 'B-L3-26'  Hard distance 0.0000 m at (18.000, 3.000, 10.000)
```

The generator reports 9 expected duct/beam clashes, and the check finds those 9.

Render a 640 by 480 isometric view to a PNG:

```
plumb render gen-b.ifc -o gen-b-iso-640x480.png --view iso --width 640 --height 480
```

```
.../gen-b-iso-640x480.png
```

## Examples and conventions

The examples use short file names. The output was captured from files in a scratch directory, so paths in the output are shortened with `...`. The Revit fixture is at `fixtures/rvt/synthetic-2024.rvt`. The generated models (`gen1.ifc`, `gen-b.ifc`, `ed2.ifc`) come from `plumb gen` and `plumb edit` in the sections below.

## Commands

| Command | Purpose |
|---|---|
| `info` | Print an overview of a Revit or IFC model |
| `search` | Search elements by type, name, storey, GlobalId or property |
| `clash` | Find hard clashes and clearance violations between elements |
| `render` | Render a PNG view of the model |
| `edit` | Apply a JSON list of edit operations and write the result as IFC |
| `convert` | Convert a Revit or IFC file to an IFC file |
| `gen` | Generate a synthetic IFC4 building for tests and benchmarks |
| `mcp` | Serve the model to Claude over MCP (JSON-RPC on stdin and stdout) |
| `bench` | Time the import (Revit files only), parse, index, geometry, clash, render and write stages |

Every command that takes a file accepts a Revit file (`.rvt`, `.rfa`, `.rte`, `.rft`) or an IFC file, except `gen`, which makes its own model.

### info

`plumb info <FILE> [--json]` prints the model summary. For a Revit file it adds a `source:` line with the Revit release, the build and the reader. The example is in Quick start. Use `--json` for one JSON document:

```
plumb info --json fixtures/rvt/synthetic-2024.rvt
```

```
{"path":".../fixtures/rvt/synthetic-2024.rvt","source":{"version":2024,"build":"20230101_0000(x64)","reader":"rvt-rs 0.29.0","partial":false,"notes":[]},"schema":"IFC4","entities":24,"elements":0,"spatial":2,"length_unit_scale":1.0,"storeys":[],"counts_by_type":[],"bounds":null,"undo_depth":0,"redo_depth":0}
```

Lengths are reported in metres. The `length unit:` line gives the scale of the file's own units. The generated models in the examples below are in millimetres (`0.001 m per model unit`).

### search

`plumb search <FILE> [--type T]... [--name S] [--storey S] [--guid G]... [--prop [PSET.]NAME[=VALUE]] [--limit N] [--json]` lists matching elements. `--type` takes an IFC type name such as `IfcWall` and can be repeated. `--limit` caps the number listed.

```
plumb search gen1.ifc --type IfcWall --limit 3
```

```
12 element(s) (showing 3)
#609 IfcWall 1Wyq9wrXtIsOESw3KqQMXn name=W-L1-S storey=Level 1
#623 IfcWall 1iD6$h_r1gFYjVejEW5gj$ name=W-L1-N storey=Level 1
#637 IfcWall 0UZ$4o6PL1W1olb0$5_yEf name=W-L1-W storey=Level 1
```

With `--limit`, the first line gives the total and the number listed. With `--json`, `count` is the total (`"count":12` here) and `"truncated":true` says that the limit cut the list. The MCP `query` tool reports the total too, as shown in the MCP section.

A property filter has the form `Pset.Name=Value`. On the edited model below it finds the wall that was given a fire rating of 90:

```
plumb search ed2.ifc --prop Pset_WallCommon.FireRating=90
```

```
1 element(s)
#609 IfcWall 1Wyq9wrXtIsOESw3KqQMXn name=W-L1-S renamed storey=Level 1
```

The same filter on `01.ifc` returns `0 element(s)`.

An unfiltered search on the Revit fixture lists its two spatial entries, and a type filter that matches nothing returns zero:

```
plumb search fixtures/rvt/synthetic-2024.rvt
```

```
2 element(s)
#20 IfcSite 3XwUud8$_6nea1TZT81Dk5 name=Default Site storey=-
#22 IfcBuilding 0J2qRqzNM3CgHqG5JIA7rq name=Default Building storey=-
```

```
plumb search fixtures/rvt/synthetic-2024.rvt --type IfcWall
```

```
0 element(s)
```

### clash

`plumb clash <FILE> [--a TYPES] [--b TYPES] [--tolerance M] [--clearance M] [--limit N] [--fail-on-clash] [--json]` finds hard clashes and clearance violations. `--a` and `--b` take comma-separated IFC type names. With no `--a`, every element is in set A. With no `--b`, the check tests set A against itself. `--tolerance` and `--clearance` are in metres.

The example in Quick start checks ducts against beams and finds the 9 expected clashes. Each line gives the two elements, the kind of clash, the distance in metres and the point.

Add `--fail-on-clash` to get exit status 2 when at least one clash is found. This is useful in a script:

```
plumb clash gen-b.ifc --a IfcDuctSegment --b IfcBeam --fail-on-clash
```

The first line of the output is the same as in Quick start, and the exit status is 2.

Add `--json` for the whole report, or `--limit` to list fewer clashes. The `total` field still counts every clash, and `truncated` says whether the limit cut the list:

```
plumb clash gen-b.ifc --a IfcDuctSegment --b IfcBeam --limit 2 --json
```

```
{"set_a":6,"set_b":93,"total":9,"clashes":[{"a":{"id":687,"global_id":"2bKXdxcSpOpr42loMD5j_l","ifc_type":"IfcDuctSegment","name":"Duct L1-1","storey":"Level 1"},"b":{"id":489,"global_id":"1m5YlGbulb2MV5VMMI_y$G","ifc_type":"IfcBeam","name":"B-L1-20","storey":"Level 1"},"kind":"hard","distance":0.0,"point":[6.0,3.0,3.0]},{"a":{"id":687,"global_id":"2bKXdxcSpOpr42loMD5j_l","ifc_type":"IfcDuctSegment","name":"Duct L1-1","storey":"Level 1"},"b":{"id":519,"global_id":"2oIvVGA38lLRDnm87hbo2w","ifc_type":"IfcBeam","name":"B-L1-23","storey":"Level 1"},"kind":"hard","distance":0.0,"point":[12.0,3.0,3.0]}],"truncated":true}
```

Without `--a` and `--b`, the check tests all 177 elements of `gen-b.ifc` against each other. It reports 406 clashes, including slab-to-column and slab-to-wall contacts at `0.0000 m`. Contact counts as a hard clash here. Narrow the types with `--a` and `--b` to get a useful list.

### render

`plumb render <FILE> -o <PNG> [--view top|front|right|iso] [--width W] [--height H] [--highlight REF]... [--focus REF]...` writes a PNG and prints its path. The default view is `iso`, and the default size is 800 by 600. Width and height must be from 1 to 4096.

`--highlight` and `--focus` take an element reference: `#id`, a bare id, a GlobalId, or `eid:<ElementId>` for Revit models. This draws the duct from the clash example highlighted and frames the camera on it:

```
plumb render gen-b.ifc -o gen-b-iso-hl.png --view iso --highlight '#687' --focus '#687'
```

```
.../gen-b-iso-hl.png
```

A reference that does not resolve stops the command with exit status 1. For example, `#1` does not exist in `gen-b.ifc`:

```
error: element reference '#1' does not resolve
```

### edit

`plumb edit <FILE> --ops <JSON_FILE> -o <OUT_IFC> [--json]` applies a JSON array of operations as one transaction and writes the result as IFC. Each operation is tagged with `op`. This README uses three tags, `set_name`, `move` and `set_property`. This is the operations file used below:

```
[
  {"op":"set_name","id":609,"value":"W-L1-S renamed"},
  {"op":"move","id":609,"delta":[1000.0,0.0,0.0]},
  {"op":"set_property","id":609,"pset":"Pset_WallCommon","name":"FireRating","value":"90"}
]
```

Apply it to a generated model:

```
plumb edit gen1.ifc --ops ops.json -o ed1.ifc
```

```
applied 3 operation(s) to 'gen1.ifc': added 2, modified 3, removed 0
wrote 'ed1.ifc' (2087 entities)
```

Add `--json` to see the changeset. The IDs are the entity IDs in the file:

```
plumb edit --json gen1.ifc --ops ops.json -o ed2.ifc
```

```
{"changeset":{"added":[2086,2087],"modified":[602,609,611],"removed":[]},"entities":2087}
```

Lengths in this file are in millimetres, so `delta` of `1000.0` moves the wall 1 m. The maximum x of the model bounds changes from 24.400 m to 25.400 m, as `plumb info ed2.ifc` reports. A `set_name` with a `null` value clears the name.

An empty operations file (`[]`) gives an empty changeset, and the output is a byte-for-byte copy of the input:

```
plumb edit --json gen1.ifc --ops ops-empty.json -o ed-empty.ifc
```

```
{"changeset":{"added":[],"modified":[],"removed":[]},"entities":2085}
```

An operation on an entity that does not exist stops the whole edit with exit status 1, and no output file is written:

```
plumb edit gen1.ifc --ops ops-bad.json -o ed-bad.ifc
```

```
error: entity #999999 not found
```

Here `ops-bad.json` holds `[{"op":"set_name","id":999999,"value":"nope"}]`.

Every operation is checked before any is applied. An operation must be a JSON object, and a key that its `op` does not take is an error that names the key, so a misspelled key cannot be skipped without notice. Here `ops-typo.json` holds `[{"op":"set_name","id":609,"valeu":"W-L1-S renamed"}]`:

```
plumb edit gen1.ifc --ops ops-typo.json -o ed-typo.ifc
```

```
error: invalid ops JSON in 'ops-typo.json': unknown field `valeu`, expected `id` or `value` at line 1 column 52
```

The text operations (`set_name`, `set_description`, `set_object_type` and `set_tag`) need `value`. Write `"value":null` to clear the field. An operation without `value` stops the edit with `` missing field `value` ``. In each of these cases the exit status is 1 and no output file is written.

An edit output must not be a Revit file name or an existing Revit file. See the refusal rule under `convert`.

### convert

`plumb convert <FILE> -o <OUT_IFC> [--json]` writes a Revit or IFC file as an IFC file. The output is IFC even when the input is a Revit file:

```
plumb convert fixtures/rvt/synthetic-2024.rvt -o conv.ifc
```

```
wrote '.../conv.ifc' (24 entities, 0 elements)
```

An unedited model is written byte for byte. An IFC input is copied unchanged. A Revit input gives exactly the IFC text that rvt-rs's own command writes for it, `SOURCE_DATE_EPOCH=0 rvt-ifc <FILE>`. plumb fixes the header timestamp at 0, so every run writes the same bytes. With `--json`, `bytes` is the number of bytes written.

A Revit name as the output is refused, with exit status 1 and nothing written:

```
plumb convert fixtures/rvt/synthetic-2024.rvt -o x.rvt
```

```
error: cannot write '.../x.rvt': plumb never writes Revit files: '.../x.rvt' is a Revit file name, so nothing was written; write IFC instead
```

The same refusal applies to `edit`, `render` and `gen`. Each of them refuses an output that has a Revit file name (`.rvt`, `.rfa`, `.rte`, `.rft`), and each refuses an existing Revit file. Trailing dots or spaces and `:` stream suffixes (`x.rvt.`, `x.rvt:s`) still count as Revit names. A link that points to a Revit name is refused too. The message gives the reason. An existing Revit file given as `-o` is refused the same way, so nothing is overwritten.

### gen

`plumb gen -o <OUT_IFC> [--storeys N] [--bays-x N] [--bays-y N] [--bay-size M] [--storey-height M] [--ducts N] [--no-clash-ducts] [--metres] [--seed N] [--json]` writes a synthetic IFC4 building for tests and benchmarks. The defaults give 3 storeys, 60 columns, 93 beams, 3 slabs, 12 walls and 3 doors, with 6 duct segments routed through beams.

```
plumb gen -o gen1.ifc
```

```
wrote 'gen1.ifc'
storeys 3, columns 60, beams 93, slabs 3, walls 12, doors 3
ducts 6, expected duct/beam clashes 9, entities 2085
```

`--no-clash-ducts` routes no duct through a beam. The expected count then becomes 0, and the duct/beam clash check finds 0 clashes. `--metres` writes coordinates in metres instead of millimetres.

### mcp

`plumb mcp <FILE>` opens the model and serves it over MCP. It reads JSON-RPC messages from stdin and writes replies to stdout. The session below is a file of four lines, one message per line:

```
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"facts-check","version":"0"}}}
{"jsonrpc":"2.0","method":"notifications/initialized"}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"query","arguments":{}}}
```

Run it against the Revit fixture:

```
plumb mcp fixtures/rvt/synthetic-2024.rvt < mcp-in.jsonl
```

The server replies to ids 1, 2 and 3. The notification gets no reply. The reply to the `query` call with empty arguments is the model summary:

```
{"jsonrpc":"2.0","id":3,"result":{"content":[{"text":"{\"path\":\".../fixtures/rvt/synthetic-2024.rvt\",\"source\":{\"version\":2024,\"build\":\"20230101_0000(x64)\",\"reader\":\"rvt-rs 0.29.0\",\"partial\":false,\"notes\":[]},\"schema\":\"IFC4\",\"entities\":24,\"elements\":0,\"spatial\":2,\"length_unit_scale\":1.0,\"storeys\":[],\"counts_by_type\":[],\"bounds\":null,\"undo_depth\":0,\"redo_depth\":0}","type":"text"}],"isError":false}}
```

The server answers `ping` with an empty result (`{}`). An unknown method gets a JSON-RPC error. The server holds one model open. It exposes four tools:

| Tool | Arguments | What it does |
|---|---|---|
| `query` | `element`, `filter`, `properties` | With no arguments, returns the model summary. With `element`, returns one element's details. With `filter`, returns the matching elements, and `properties: true` adds their property sets. A filter with `limit` reports `count` (the total) and `truncated`. |
| `clash` | `a`, `b`, `tolerance`, `clearance`, `limit` | Runs the same clash check as the `clash` command and returns the report. `a` and `b` are query objects, not strings, for example `{"types":["IfcDuctSegment"]}`. A plain string such as `"IfcDuctSegment"` returns an error result. |
| `render` | `view`, `width`, `height`, `highlight`, `focus`, `dim_others` | Returns a PNG image and a text line with the view, size, element count and highlighted count, for example `top 64x48, 177 elements, 0 highlighted`. |
| `edit` | `ops`, `undo`, `redo`, `save`, `preview` | Applies operations, undoes or redoes an edit, or saves the model as IFC. `preview` defaults to true, so an edit returns a PNG image as well as the changeset. Set `"preview":false` to get the changeset text only. |

Element references can be `#id`, a bare id, a GlobalId, or `eid:<ElementId>` for Revit models. Invalid arguments and unresolved references come back as error results (`isError: true`). For example, `element "#999999"` returns `element reference '#999999' does not resolve`. They do not stop the server.

Arguments are strict. A key that a tool does not take, at any depth, is an error result that names the key, and nothing is changed. Filters, clash sets and operations must be JSON objects. For example, this call misspells `preview`:

```
{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"edit","arguments":{"undo":true,"previw":false}}}
```

```
{"jsonrpc":"2.0","id":5,"result":{"content":[{"text":"unknown argument 'previw' for edit; it takes ops, undo, redo, save and preview.","type":"text"}],"isError":true}}
```

A save to a FIFO that no process is reading returns an error result at once instead of waiting for a reader.

### bench

`plumb bench <FILE> [--runs N] [--json]` times each stage of the work, with a median for each. For a Revit file it also times the import. The timings below come from one run on a busy machine. They show the output shape only, and they are not benchmarks. The fixture has no elements, so its geometry, clash and render times cover an empty model.

```
plumb bench fixtures/rvt/synthetic-2024.rvt --runs 1 --json
```

```
{"bytes":20480,"clash_ms":0.007188,"clashes":0,"elements":0,"entities":24,"file":".../fixtures/rvt/synthetic-2024.rvt","geometry_ms":0.26519899999999996,"import_ms":1.497712,"index_ms":0.003374,"meshes":0,"parse_mb_per_s":101.38162808065721,"parse_ms":0.016068,"render_ms":0.8399530000000001,"runs":1,"source_format":"revit","step_bytes":1629,"write_ms":0.023339000000000002}
```

#### Numbers on real Revit files

`plumb bench --runs 5 --json` was run on 85 public Revit files: 74 projects (`.rvt`) and 11 families (`.rfa`), from Revit 2015 to Revit 2027, 1532 MB in all. It succeeded on every file. The machine had 4 vCPUs (Intel Xeon, 2.30 GHz) and 16 GB of RAM, and nothing else was running. Each stage time is the median of the 5 runs, and a file's total is the sum of its stage medians. The binary was the v0.4.2 release build; v0.4.3 changes none of the timed code.

| Per file | Median | Range |
|---|---|---|
| Import throughput | 6.5 MB/s | 1.8 to 12.7 MB/s |
| Total time | 2.4 s | up to 47.8 s |
| Peak memory (RSS) | 254 MB | up to 5,859 MB |

- The import (rvt-rs reads the file and writes IFC) takes 82.8% of all the time measured.
- The 74 projects gave 202,204 elements. The 11 families gave none.
- The slowest file was `snowdon_towers_sample_architectural.rvt` (Revit 2024, 90 MB, 6,025 elements): import 37.3 s, total 47.8 s, peak memory 5,859 MB. The largest file, `AdvancedProject_Revit21.rvt` (114 MB, 1,700 elements), took 9.3 s in total and peaked at 932 MB.

## MCP server

Point an MCP client at `plumb mcp <FILE>` and it can read the model, check clashes, render views and edit the model. Edits stay in memory until they are saved, and a save writes IFC. See the `mcp` command above for the protocol and the four tools.

## What a Revit import gives you

- The Revit file is read by rvt-rs and written to an IFC4 model in memory. Geometry comes from rvt-rs's IFC export. The rest of plumb works on that IFC model in the same way it works on an IFC file.
- How much of a Revit file is read depends on rvt-rs and on the Revit release. The fixture in this repository is a Revit 2024 file with no elements. The examples in this README use that fixture, generated models and IFC files only.
- A partial read is not an error. `info` reports it with a `partial read` line and `note:` lines that say why. No partial Revit file is among the examples here.
- Element references of the form `eid:<ElementId>` are meant to resolve on Revit models. The design gives each element's Revit ElementId as its IFC Tag, and GlobalIds come from the file. The fixture has no elements, so this README does not show a successful `eid:` lookup. On an IFC file, `eid:1` does not resolve.
- plumb never writes Revit files. An output path with a `.rvt`, `.rfa`, `.rte` or `.rft` name, or an existing Revit file, is refused, and nothing is written. Edits and conversions are saved as IFC.

## Workspace crates

| Crate | Purpose |
|---|---|
| `plumb-math` | Vectors, 4x4 matrices, bounding boxes and triangle meshes |
| `plumb-step` | STEP Part 21 parser and writer |
| `plumb-ifc` | IFC semantics: element index, spatial tree, properties, search, units and GUIDs |
| `plumb-geom` | IFC geometry to world-space triangle meshes in metres |
| `plumb-clash` | Hard clash and clearance engine on meshes |
| `plumb-render` | Software rasterizer that produces a PNG |
| `plumb-edit` | Edit operations, atomic transactions, undo and redo |
| `plumb-mcp` | MCP stdio JSON-RPC server and tool handler trait |
| `plumb-gen` | Synthetic IFC4 building generator for tests and benchmarks |
| `plumb-rvt` | Revit files to IFC4 STEP text in memory, through rvt-rs |
| `plumb-core` | Session that ties the crates together, and the MCP tool handler |
| `plumb-cli` | The `plumb` binary |

The `fixtures/` directory holds small test files with known facts. The `docs/` directory holds the architecture and API contract.

## License

License: not chosen yet
