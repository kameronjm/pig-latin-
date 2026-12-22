Vibe BIM is real: I built a tool that lets Claude open Revit files without Revit, find the clashes and show them. On three sample models it checks clashes 6 to 17x faster than IfcOpenShell.

Full disclosure: this is my project. I asked for it and bossed Claude around for two days. Claude wrote the Rust.

If you work with building models, you know the routine. Someone sends a `.rvt`, you don't have the right Revit release or a seat for it, and Claude can't open the file either. The usual way out is an IFC export and a pile of Python scripts.

So there's **plumb** now. It's one program with a command line and an MCP server. It opens Revit projects saved by Revit 2015 to 2027 (and IFC files), runs clash checks, draws pictures, answers questions about the model and edits it. Edits are saved as IFC, your `.rvt` stays as it is. There's no link to a running Revit, it only works on files. plumb itself doesn't go online, but what it tells Claude goes to Claude like the rest of your chat.

Reading the Revit format is not my work. That's rvt-rs by someone else (Apache-2.0), and without it there would be no plumb: https://github.com/DrunkOnJava/rvt-rs

[IMAGE: docs/images/one-clash.png]

# With Claude

    claude mcp add --scope user plumb -- /path/to/plumb mcp

Then: "Open C:\models\tower.rvt with plumb. Which ducts run through beams? Show me the worst one."

Claude gets five tools: open, query, clash, render and edit. For a clash it can ask for a picture with one element in red, the other in blue and the rest pale. An edit comes back with a picture of what changed, and it can be undone.

Is that any better than Claude just writing Python? I had a small Claude model do 16 tasks on Autodesk's sample house, saved as IFC so that both sides can open it: count the external walls, rename a door type, find the slabs that a column runs into, that kind of thing. Three runs per task and side, a fresh agent each time, plumb as a command line. A script checked the answers. All 96 were right.

|16 tasks, 3 runs each|Python + IfcOpenShell|plumb|
|:-|:-|:-|
|2 clash tasks: time per run|41 s to 5 min 22 s|**10 to 21 s**|
|2 clash tasks: tokens Claude wrote per run|7,691|**2,254**|
|14 other tasks: time per run|**12 s**|16 s|
|14 other tasks: steps per run|**4.0**|6.6|

So plumb wins on clash checks and loses on simple questions. My guess is that Claude already knows IfcOpenShell. For plumb it had to read the help page first, in every run. (The plumb numbers are from its second try. The first one took 7.6 steps on those 14, and after that the help page got better.) IfcOpenShell can't open the `.rvt` at all, though.

# Speed

Against IfcOpenShell, the usual open source library for IFC, on three Autodesk sample projects saved as IFC. Median of 5 runs on 4 cores of a 2.1 GHz Xeon.

|Clash check of everything|IfcOpenShell|plumb|
|:-|:-|:-|
|House, 33 MB|6.7 s|**0.90 s**|
|Structure, 41 MB|5.0 s|**0.86 s**|
|Ventilation, 74 MB|11.3 s|**0.67 s**|

Both cut the openings out of the walls first. The answers aren't quite the same, though. IfcOpenShell reports 7,068 clashes in the three models, and plumb leaves out 2,233 of them on purpose, because the two parts belong together, like a door in its own wall. Nearly all of those are joints in the ductwork, like a duct and its fitting: in the ventilation model it's 6 clashes with plumb and 2,203 with IfcOpenShell. (For all but 8 the file says that they're joined. Those 8 are plumb's own call, from where they sit.) plumb also reports 646 that IfcOpenShell doesn't. Claude measured the distance for each of those: 644 touch, cross or sit inside each other, and the other two are round ducts 0.2 mm apart.

Nothing here was timed against Revit itself, so I can't tell you how it compares with that.

# What it can't do yet

* Files from Revit 2022 and older mostly come out as bounding boxes (83% of the elements in 43 sample projects). From 2023 on it's under 1%. plumb says how many there are and marks every clash with one of them.
* Family files (`.rfa`) open, but most look empty. No views, sheets or schedules.
* Big projects take a while to read. One of 95 MB needs 41 seconds and 0.9 GB of memory to open, those of 15 to 20 MB take 1 to 9 seconds.
* It was tested on 85 public sample files. No real project from a firm yet.
* There's no download yet, you build it with cargo. The tests run on Windows, macOS and Linux.

# How Claude built it

One Claude agent planned the work, checked the results itself, fixed what was broken and merged it all. Swarms of a small Claude model did the research, wrote first versions and tests, and attacked the finished code: 1,326 agents in two days. A piece usually went to two or three rivals, and a judge ran everything again. The judges threw out 102 of 161 results in the first rounds. In the review rounds after that, 31 of 200 agents got fired, mostly because their claims didn't hold up. They reported plenty of bugs that weren't there. They also found real ones. One of the last: when two elements clashed in one spot and touched in another, plumb called the clash too deep. That was 48 of the 4,213 in the structure model.

It came to about 25,000 lines of Rust, plus 79,000 lines for the 4,298 tests.

Source: https://github.com/kameronjm/pig-latin- (the name is left over from an older project)

Licence: [LICENSE]

Revit is a trademark of Autodesk. They didn't make or endorse this.

If you have a Revit file that comes out wrong, I'd like to hear what's missing.
