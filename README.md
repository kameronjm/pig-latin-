# plumb

plumb opens Revit models without Revit, for you and for Claude. It reads `.rvt` files from Revit 2015 to 2027, finds clashes, draws pictures of the model, answers questions about it, and edits it. The result is saved as a new IFC file. plumb never writes to a Revit file.

It is one program with a command line, and with an MCP server: that is how Claude Code and Claude Desktop use other programs. plumb itself never connects to the internet. When Claude uses it, the answers of plumb, such as names, properties and pictures, go to Claude as part of the chat.

![Isometric view of a three-storey building. Three ducts and the nine beams they run through are drawn in red, the ones on the lower storeys paler because walls and slabs hide them.](docs/images/clash.png)

*A building made by `plumb gen`. The ducts and the beams they run through are in red, and paler where something hides them.*

## Start here

**1. Build it.** There is no download yet. You need git and [Rust](https://rustup.rs), and Rust needs a linker: on Windows, its installer offers the Visual Studio C++ build tools; say yes. On macOS, run `xcode-select --install`. On Ubuntu, run `sudo apt install build-essential`. Then open a new terminal:

```
git clone https://github.com/kameronjm/pig-latin- plumb
cd plumb
cargo build --release -p plumb-cli
```

The program is now `target/release/plumb`, or `target\release\plumb.exe` on Windows. It is one file, and it needs nothing else to run. The examples below write `plumb` for it: put that folder on your PATH, or type the full path, in quotes if it has spaces.

**2. Look at a model.** Here `model.rvt` stands for your own Revit or IFC file.

```
plumb info model.rvt
plumb search model.rvt --type IfcWall --storey "Level 2"
plumb clash model.rvt --a IfcDuctSegment --b IfcBeam --tolerance 0.01
plumb render model.rvt -o model.png
```

**3. Give it to Claude.** For Claude Code:

```
claude mcp add --scope user plumb -- /full/path/to/plumb mcp
```

On Windows, the path is like `C:\tools\plumb.exe`. `claude mcp list` then lists plumb.

For Claude Desktop, open Settings in the Claude menu, then Developer, Edit Config, and add this to the file. If it has `mcpServers` already, add only the `plumb` part inside. In JSON, a Windows path needs its backslashes doubled. Then quit Claude Desktop and start it again.

```json
{
  "mcpServers": {
    "plumb": {
      "command": "C:\\tools\\plumb.exe",
      "args": ["mcp"]
    }
  }
}
```

Then ask, with the full path of the file the first time:

- "Open C:\models\tower.rvt with plumb. What is in it?"
- "Which ducts on level 2 run through beams? Show me the worst one."
- "Set the fire rating of the stair walls to 1 HR and save the model as C:\models\checked.ifc."

A large project can take a minute to read. If Claude says that it is still loading, ask again a little later.

## How much to trust it

plumb reads Revit files through [rvt-rs](https://github.com/DrunkOnJava/rvt-rs), which works out the file format without Autodesk's software. It does not get everything, and plumb tells you when it knows that something is missing.

**Shapes.** Where rvt-rs cannot read the shape of an element, the element is drawn as its bounding box, the smallest upright box around it. Then a clash with it is possible, not certain. `info` counts these elements, and every clash with one is marked. How many there are depends mostly on the Revit release. In 74 public sample projects:

| Revit release | Projects | Elements | Drawn as boxes |
|---|---|---|---|
| 2015 to 2022 | 43 | 90,116 | 83% |
| 2023 to 2027 | 31 | 112,088 | under 1% |

**Damaged files.** A Revit file that was cut off, for example by a download that broke off, normally does not open, and plumb says that it is not complete. One that is damaged somewhere in the middle often still opens, with elements missing. plumb checks the blocks that hold the model against their checksums, and whether one is missing. If so, `info` says where, and the commands that work with the model warn that only a part of the file could be read.

**What is not read or done**

- Family files (`.rfa`) open, but most of them look empty.
- Of a project's phases, only the last is read, and of its design options only the primary ones. Views, sheets and schedules are not read.
- Projects of Revit 2022 and older, and a few newer ones, come without storeys. There the level that an element names, if it names one, stands for its storey.
- A wall that ends at a sloping roof in Revit can stick out through that roof: rvt-rs often reads it at its full height.
- Round shapes are drawn with 16 flat sides. Between its corners, a round duct of 200 mm is up to 2 mm too thin on each side, so two ducts that only just touch can be missed.
- A clash check says that two elements meet and how deep the clash is. It does not measure the common volume. When the surface of an element has a gap in the file, plumb cannot tell its inside from its outside. Then it gives the depth that the boxes around the two elements have in common: often more than the real one, never less.

Compare what matters with Revit itself before you act on it.

## Commands

| Command | What it does |
|---|---|
| `info` | Prints an overview: storeys, element types, size, and what is missing |
| `search` | Lists elements by type, name, storey, GlobalId or property |
| `show` | Prints everything about one or more elements |
| `clash` | Finds elements that run into each other, or are too close |
| `render` | Draws a PNG from above, the front, the right or a corner |
| `edit` | Applies a list of edits and saves the result as IFC |
| `convert` | Saves a Revit or IFC file as IFC |
| `gen` | Makes a test building |
| `mcp` | Serves a model to Claude over MCP |
| `bench` | Measures the time of each step |

Every command that takes a file accepts Revit files (`.rvt`, `.rfa`, `.rte`, `.rft`) and IFC files. `plumb <command> --help` lists all options. With `--json`, the output is one JSON document (all commands but `render` and `mcp`). After an error the exit status is 1, and the message is on standard error. Otherwise it is 0; only `clash --fail-on-clash` has two more.

Reading a Revit project takes most of the time, and every command reads the file again. For several commands on a large project, convert it once and use the IFC file.

The examples below are real: a test runs them all.

### gen and info

```console
$ plumb gen -o office.ifc
wrote 'office.ifc'
storeys 3, columns 60, beams 93, slabs 3, walls 12, doors 3
ducts 6, expected duct/beam clashes 9, entities 2085
$ plumb info office.ifc
file: office.ifc
project: Synthetic building
schema: IFC4
entities: 2085
elements: 177
spatial: 5
length unit: 0.001 m per model unit
storeys: 3
  Level 1 elevation 0.000 m
  Level 2 elevation 3.500 m
  Level 3 elevation 7.000 m
types: 6
  IfcBeam 93
  IfcColumn 60
  IfcWall 12
  IfcDuctSegment 6
  IfcDoor 3
  IfcSlab 3
bounds: min (-0.400, -0.400, -0.250) max (24.400, 18.400, 10.250)
```

Positions, sizes and distances are in metres, in what plumb prints and in what you give it, whatever unit the file uses. Only the values of properties are printed as they are in the file, in its unit, which `info` shows as `length unit`.

`search` also finds rooms, storeys, the building and the site. `info` counts these as `spatial`, not as elements.

### search and show

`--type` takes an IFC type, or several separated by commas. `--name` and `--description` look for a part of the text. `--storey` takes the name of a storey, or a part of it when no storey has exactly that name. `--prop` takes `Name`, `Name=value` or `Set.Name=value`; with nothing after the `=`, as in `FireRating=`, it finds the elements that have no value for it. `--guid` takes a GlobalId. Except there, upper and lower case count as the same.

```console
$ plumb search office.ifc --type IfcDuctSegment --storey "Level 1"
2 element(s)
#687 IfcDuctSegment 2bKXdxcSpOpr42loMD5j_l name=Duct L1-1 storey=Level 1
#700 IfcDuctSegment 3IHG9zepF5qLVn$lKGsBob name=Duct L1-2 storey=Level 1
$ plumb show office.ifc 687
#687 IfcDuctSegment 2bKXdxcSpOpr42loMD5j_l name=Duct L1-1 storey=Level 1
  bounds: min (0.500, 2.800, 2.850) max (23.500, 3.200, 3.150)
  Pset_DuctSegmentCommon
    Reference = DUCT-L1-1
```

`show` also names the materials with the thickness of each layer, the size of a door or a window, and the wall it sits in, when the file has them. `search --details` prints all of this for every element that it finds, which answers questions such as "how high is each wall?" with one command.

You can refer to an element by its number in the file (`687` or `"#687"`), by its GlobalId (the code that IFC gives each element), or, in a Revit model, by its Revit element id (`eid:493612`). Put a number with `#` in quotes, because most shells read `#` as a comment.

A question that finds nothing says why:

```console
$ plumb search office.ifc --type IfcPipe
0 element(s)
hint: No element is of type 'IfcPipe'. Types in this model: 'IfcBeam', 'IfcColumn', 'IfcWall', 'IfcDuctSegment', 'IfcDoor', 'IfcSlab', 'IfcSite', 'IfcBuilding', 'IfcBuildingStorey'.
```

### clash

`--a` and `--b` take IFC types, separated by commas. Without `--b`, the elements of set A are checked against each other. The worst clash comes first; clashes with an element that is only known as a box come after the others.

```console
$ plumb clash office.ifc --a IfcDuctSegment --b IfcBeam --limit 3
set A: 6 element(s); set B: 93 element(s)
clashes: 9 (showing 3)
  #687 IfcDuctSegment 'Duct L1-1' <-> #489 IfcBeam 'B-L1-20'  Hard overlap 0.3000 m at (6.000, 3.000, 3.000)
  #687 IfcDuctSegment 'Duct L1-1' <-> #519 IfcBeam 'B-L1-23'  Hard overlap 0.3000 m at (12.000, 3.000, 3.000)
  #687 IfcDuctSegment 'Duct L1-1' <-> #549 IfcBeam 'B-L1-26'  Hard overlap 0.3000 m at (18.000, 3.000, 3.000)
```

Elements that belong together are not checked against each other: a door or a window and what it sits in, an element and its own parts, and what the file itself joins, such as a pipe and its fitting, two walls at a corner, or a floor and its finish. In Autodesk's plumbing sample this leaves 30 clashes of 5,386. Many files do not say which walls are joined. Then those that meet at a corner are listed, with an overlap of 0.

Openings are cut out of walls and floors, so a pipe that passes through a sleeve or a shaft is no clash.

`overlap` says how deep the clash is: the narrowest width of what the two elements have in common. A pipe in a sleeve that is a millimetre too narrow has only a thin ring in common with the wall; there it is the thickness of that ring, one millimetre. It is 0 for elements that only touch, which count as clashes too. `--tolerance 0.01` leaves out every overlap below 1 cm. `--clearance 0.05` also reports elements that do not touch but are closer than 5 cm, whatever the tolerance is.

For a script, `--fail-on-clash` gives exit status 2 when there is a clash, and 3 when there is none because nothing was checked, for example after a typing mistake in a type.

### render

```console
$ plumb render office.ifc -o office.png
office.png
$ plumb render office.ifc -o one-clash.png --clash 687 489
one-clash.png
```

`--clash` takes the two elements of a clash. The first is red, the second blue, and the picture is framed on the place where they meet. Where one is inside the other, both show:

![A red duct runs through a blue beam. The part of the duct that is inside the beam shows through it in purple. Everything else is pale.](docs/images/one-clash.png)

`--view` is `top`, `front`, `right` or `iso`. `--highlight` draws any element in red and makes the others paler, so that you see it through what hides it. `--focus` frames the picture on an element. `--width` and `--height` go up to 4096. An element that is only known as a box is see-through.

### edit

The edits are a JSON file. All of them are applied, or none. `plumb edit --help` shows every operation.

<!-- file: edits.json -->
```json
[
  {"op": "set_property", "id": 609, "pset": "Pset_WallCommon", "name": "FireRating", "value": "1 HR"},
  {"op": "set_description", "id": 609, "value": "Check with structure"},
  {"op": "move", "id": 687, "delta": [0, 0, 0.5]}
]
```

```console
$ plumb edit office.ifc --ops edits.json -o checked.ifc
applied 3 operation(s) to 'office.ifc': added 2, modified 3, removed 0
wrote 'checked.ifc' (2087 entities)
$ plumb search checked.ifc --prop "FireRating=1 HR"
1 element(s)
#609 IfcWall 1Wyq9wrXtIsOESw3KqQMXn name=W-L1-S storey=Level 1
$ plumb clash checked.ifc --a IfcDuctSegment --b IfcBeam --limit 0
set A: 6 element(s); set B: 93 element(s)
clashes: 6 (showing 0)
```

A move is in metres, along the axes of the model. The duct went up by half a metre, clear of its three beams. What belongs to an element goes along: the openings of a wall with the doors in them, the parts of an assembly, everything on a storey. A door takes its opening along. Nothing else moves.

`delete` takes along what only the deleted element used: its shape, its openings, its property sets. The doors of a deleted wall stay, and so does the opening of a deleted door, and everything on a deleted storey. plumb names what stays.

A misspelled operation, key or id stops the edit before anything is written:

<!-- file: wrong.json -->
```json
[{"op": "set_name", "id": 609, "valeu": "W-101"}]
```

```console
$ plumb edit office.ifc --ops wrong.json -o checked.ifc
error: invalid ops JSON in 'wrong.json': unknown field `valeu`, expected `id` or `value` at line 1 column 48
```

plumb writes the whole file again after an edit, so its text changes in more places than the edit: a number can be written in another way. Without an edit, the file is copied as it is.

### convert

```console
$ plumb convert fixtures/rvt/synthetic-2024.rvt -o model.ifc
wrote 'model.ifc' (24 entities, 0 elements)
$ plumb convert fixtures/rvt/synthetic-2024.rvt -o model.rvt
error: cannot write 'model.rvt': plumb never writes Revit files: 'model.rvt' is a Revit file name, so nothing was written; write IFC instead
```

No command writes to a Revit file, or to a file with a Revit name. Any other file that has the name of the output is replaced without a question. It stays as it was until the new one is complete, so a full disk does not destroy it. `-o -` writes the file to standard output, for another program; what plumb says about it goes to standard error then.

### mcp

`plumb mcp` serves one model at a time over MCP on standard input and output. With a file, `plumb mcp <file>`, that model is opened at the start. It has 5 tools:

| Tool | What Claude can do with it |
|---|---|
| `open` | Open a Revit or IFC file in place of the open one. While that has edits that are not saved, it refuses, until they are saved or Claude says to drop them |
| `query` | Get the overview, everything about one element, or a list of elements that match a filter, with their properties and bounds if wanted |
| `clash` | Check two sets of elements, chosen by type, name, storey or property, with a tolerance and a clearance |
| `render` | Get a picture of the model, of single elements, or of a clash |
| `edit` | Apply edits, undo, redo, and save as IFC. An edit, an undo and a redo return a picture of the elements that changed |

Edits stay in memory until they are saved, and are lost when Claude or plumb stops before that. A save does not replace a file that another program has changed since plumb read it. An argument that a tool does not know is an error that names it, so a typing mistake cannot widen a search or drop a condition. Answers carry the same warnings as the command line: bounding boxes, empty sets, missing storeys, a file that is only partly read.

### bench

`plumb bench <file>` measures each step several times and prints the medians: reading a Revit file, parsing IFC, the index, the geometry, a clash check, a picture and writing.

## How well Claude does with it

A small Claude model got 16 tasks on Autodesk's sample house, saved as IFC: count the external walls, rename a door type, find the slabs that a column runs into, and so on. It did each of them three times with plumb's command line, and three times with Python and IfcOpenShell. A script checked the answers, and all 96 were right.

The two clash tasks took 10 to 21 seconds with plumb, and from 41 seconds to over 5 minutes with Python, where Claude has to write a script for the check. The other 14 were quicker with Python, 12 seconds on average against 16: Claude knows IfcOpenShell already, and has to read plumb's help first. The `.rvt` file itself opens only with plumb.

## Speed

Against [IfcOpenShell](https://ifcopenshell.org), the usual open-source library for IFC, on three Autodesk sample projects saved as IFC. Both programs answer the same question about the same file, each time in a new process. Times are the median of 5 runs on 4 cores of an Intel Xeon at 2.1 GHz.

| Model (IFC size) | Job | plumb | IfcOpenShell | Memory, in this order |
|---|---|---|---|---|
| House (33 MB) | Open, count elements by type | 0.25 s | 0.88 s | 97 and 168 MB |
| | Find elements by a property | 0.21 s | 0.99 s | 70 and 168 MB |
| | Make all triangles | 0.25 s | 6.31 s | 98 and 1,469 MB |
| | Clash check, everything | 0.90 s | 6.68 s | 175 and 1,521 MB |
| Structure (41 MB) | Open, count elements by type | 0.38 s | 1.08 s | 140 and 206 MB |
| | Find elements by a property | 0.34 s | 1.42 s | 110 and 206 MB |
| | Make all triangles | 0.35 s | 4.66 s | 140 and 949 MB |
| | Clash check, everything | 0.86 s | 4.97 s | 180 and 1,019 MB |
| Ventilation (74 MB) | Open, count elements by type | 0.65 s | 1.79 s | 251 and 342 MB |
| | Find elements by a property | 0.66 s | 2.36 s | 199 and 343 MB |
| | Make all triangles | 0.67 s | 11.10 s | 251 and 2,087 MB |
| | Clash check, everything | 0.67 s | 11.30 s | 262 and 2,266 MB |

Both programs cut the openings out of the walls and slabs. [bench/compare_ifcopenshell.py](bench/compare_ifcopenshell.py) runs the comparison and says which settings of IfcOpenShell it uses.

The answers are close. plumb reports every one of the 7,068 clashes that IfcOpenShell reports, except 2,233 pairs that belong together and that it leaves out on purpose: 2,199 joints between ducts, fittings, air terminals and devices, 30 doors, windows and skylights in their own wall or roof, and 4 stairs with their own flight or landing. The file itself joins all of these but 8, and those plumb tells by where they are. It reports 646 more. We measured the distance between the triangles of each of these pairs: 623 touch or cross, in 21 one element is inside the other, and in 2, round ducts are 0.2 mm apart.

## Development

`cargo test --workspace` runs the tests. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) is the contract: it says exactly what every part does, and the tests check it. Every pull request is tested on Linux, Windows and macOS.

| Crate | What is in it |
|---|---|
| `plumb-math` | Vectors, matrices, bounding boxes and triangle meshes |
| `plumb-step` | Reads and writes STEP, the text format of IFC files |
| `plumb-ifc` | The model: elements, storeys, properties, search, units |
| `plumb-geom` | Turns IFC geometry into triangles |
| `plumb-clash` | The clash and clearance check |
| `plumb-render` | Draws the pictures, without a graphics card |
| `plumb-edit` | Edits, all or nothing, with undo and redo |
| `plumb-rvt` | Reads Revit files through rvt-rs |
| `plumb-core` | One open model with everything above, and the MCP tools |
| `plumb-mcp` | The MCP protocol |
| `plumb-gen` | Makes test buildings |
| `plumb-cli` | The `plumb` program |

## Credits

Reading Revit files is the work of [rvt-rs](https://github.com/DrunkOnJava/rvt-rs) (Apache-2.0), used at version 0.29.0. The licences of all libraries in the program are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

Revit is a trademark of Autodesk, Inc. plumb is not made or endorsed by Autodesk.

## License

Not chosen yet. Until there is one, you may read the code, but not use it in your own work.
