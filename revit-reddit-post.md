Claude edits Revit exports blind, so I built [TOOL_NAME] to fix that

Full disclosure, I built [TOOL_NAME]. It's an open-source tool for Revit (BIM) users who work with Claude.

You export from Revit (IFC or schedule exports), hand the files to Claude, and it edits raw data it has no view of. It can't see the model, so it can't tell whether a change clashes with anything. Each fix turns into another round of guessing, and every round costs tokens.

[TOOL_NAME] gives Claude structured access to the export instead of raw files. Each edit shows a preview with [CHECKS, e.g. clearance or clash checks] before you accept it. It reads [INPUT_FORMATS] and saves back to [OUTPUT_FORMATS].

Benchmarks on [N] blind tasks with [MODEL]:

| Metric | [BASELINE_TOOL] | [TOOL_NAME] | Gain |
|:-|:-|:-|:-|
| Total tokens | [BASE_TOKENS] | [TOOL_TOKENS] | [TOKEN_GAIN]% fewer |
| Billed API cost | [BASE_COST] | [TOOL_COST] | [COST_GAIN]x cheaper |
| Total wall time | [BASE_TIME] | [TOOL_TIME] | [TIME_GAIN]x faster |

Open source under [LICENSE] ([STAGE, e.g. early beta]). Revit is an Autodesk product, and [TOOL_NAME] is not affiliated with or endorsed by Autodesk.

Website: [WEBSITE_URL]

Source: [GITHUB_URL]

What do you export from Revit today, and would this fit that workflow?
