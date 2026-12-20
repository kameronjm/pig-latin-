Vibe BIM is real: I built [TOOL_NAME], and Claude now runs checks [X]x faster, edits the live model in [X s] instead of [X min], and uses [X]% fewer tokens. [CONFIRM: name the baseline and [REVIT_VERSION] behind the speed figure] [CONFIRM: confirm live editing works in the open model] [CONFIRM: name the task behind the token figure]

Real building models with Claude in Revit hit a wall fast. Every round means exporting, waiting on slow checks, and repeating the same clicks by hand. That costs [X min] before any real design work happens.

The worst part is Claude burning tokens editing raw model files blind. Each blind edit can cost [X tokens], about [$X].

[TOOL_NAME] lets Claude work on Revit models directly. [CONFIRM: check the license name and what Claude can change in the model]

[TOOL_NAME] is free and open source. It is a tool for working with building information models (BIM), licensed under [LICENSE]. It opens [FORMAT_LIST], including IFC files and Revit project files from [REVIT_VERSION] [CONFIRM: confirm which Revit versions open and whether they open read-only]. Open a project from disk and save normal files back out, with no lock-in [CONFIRM: confirm which formats open and save back].

[TOOL_NAME] has [N_IMPORTERS] importers for [IMPORT_SOURCES] [CONFIRM: list each importer and the versions it supports]. Output to fabrication or document services runs through [EXPORT_COMMAND] for [OUTPUT_TARGETS] [CONFIRM: confirm this is the only export command].

# Speed & memory vs Revit [REVIT_VERSION]

Each job ran on [HARDWARE] using [SAMPLE_MODEL_1] and [SAMPLE_MODEL_2], timed as the median of [X] runs. [CONFIRM: same models, settings, machine and task per row for both tools, with peak RAM measured the same way]

[TOOL_NAME] won [X] of [X] timed jobs. [CONFIRM: "won" means lower median time; Peak RAM is not counted]

| Job | Revit [REVIT_VERSION] | [TOOL_NAME] | Gain |
|---|---|---|---|
| [JOB_1] (DRC-style check) | [X s] | [X s] | [X]x |
| [JOB_2] (clash or export) | [X s] | [X s] | [X]x |
| [JOB_3] (open model) | [X s] | [X s] | [X]x |
| [JOB_4] (export to sheets) | [X s] | [X s] | [X]x |
| Peak RAM | [X MB] | [X MB] | [X]% less |

Timings depend on model and hardware; these results cover [SAMPLE_MODEL_1] and [SAMPLE_MODEL_2] only.

# Live model editing with Claude

Press [SHORTCUT] in [TOOL_NAME] or run [MCP_COMMAND] to attach it to Claude.

Every edit previews on the model with a [CHECK_DIFF]. You accept or reject it, and a single undo reverts it. [CONFIRM: check-diff preview, accept/reject and undo behavior]

The default MCP server exposes [N_TOOLS] tools instead of [N_API] API functions. Claude also gets zoomed image crops, so it can see what it placed. [CONFIRM: tool and API counts for the default server, and when crops are returned]

**Blind-task comparison**

| Metric | [REVIT_VERSION] workflow | [TOOL_NAME] | Gain |
|---|---|---|---|
| Total tokens | [X tokens] | [X tokens] | [X]x |
| Billed API cost | [$X] | [$X] | [X]x |
| Total wall time | [X s] | [X s] | [X]x |
| Hardest task (turns and errors) | [X] turns, [X] err | [X] turns, [X] err | [X]x |

Results come from [N_TASKS] blind paired tasks with [CLAUDE_MODEL], with [X]/[X] passed on both. [CONFIRM: blinding and pairing method]

# Built-in native [NATIVE_FEATURE]

[TOOL_NAME] runs [NATIVE_FEATURE] natively on the open model, with no plugin or external tool [CONFIRM: confirm a clean install needs nothing else]. It checks [CHECK_LIST] with thresholds set per project, in about [X s] on [SAMPLE_MODEL_1] [CONFIRM: time it on the named model]. Results appear as a diff that Claude and you can act on: keep the changes you want, drop the rest [CONFIRM: confirm per-change keep and drop works]. It can also run in the background on [SCOPE] [CONFIRM: confirm which scopes support background runs].

## Known limits

- **[LIMIT_1]:** [LIMIT_1_DETAIL]
- **[LIMIT_2]:** [LIMIT_2_DETAIL]
- **[LIMIT_3]:** [LIMIT_3_DETAIL]
- Tested on Revit [REVIT_VERSIONS] only. Other versions are unverified. [CONFIRM: list only the versions you actually ran]
- It should not be run on live project files yet. Use a copy of the model.

# How Claude helped build it

Over [TIMEFRAME], I ran [N_AGENTS] Claude agents in isolated worktrees, producing [N_LOC] lines of [LANGUAGE] across [N_COMMITS] commits, with an orchestrator merging branches.

Free and open source under [LICENSE] ([STAGE]). Website: [WEBSITE_URL] | Source: [GITHUB_URL] | Team: [TEAM_SIZE].

Revit is a trademark of Autodesk, Inc. [TOOL_NAME] is an independent project and is not affiliated with or endorsed by Autodesk.

BIM users: if a tool like this ran checks on your model, which would you trust first?

Developers: which Revit task would you hand an agent first?
