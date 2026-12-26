#!/usr/bin/python3 -I
"""Writes CHANGELOG.md from the app's own "What's new" page, so that there is one list. tools/build-app.sh runs it."""
import json, os, re
os.chdir(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
text = open("android/app/src/main/kotlin/app/linkagent/Guide.kt").read()
part = text[text.index("val RELEASES"):text.index("/** What can be said")]
out = ["# Changelog", "", "What came with each version of the app and the laptop program, the newest first. The app shows the same under Settings, What's new."]
for entry in part.split("    Release(")[1:]:
    version, day, name, *news = [json.loads(s) for s in re.findall(r'"(?:[^"\\]|\\.)*"', entry)]
    out += ["", f"## {version}: {name}", "", day, ""] + ["- " + n.rstrip(".") + "." for n in news]
open("CHANGELOG.md", "w").write("\n".join(out) + "\n")
