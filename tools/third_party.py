"""Windows derlemesine giren Rust paketlerini ve lisanslarını THIRD_PARTY_LICENSES.txt dosyasına yazar."""
import json
import subprocess
from pathlib import Path

root = Path(__file__).resolve().parent.parent
meta = json.loads(subprocess.check_output(
    ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"], cwd=root))
packages = {p["id"]: p for p in meta["packages"]}
members = set(meta["workspace_members"])
nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
seen, queue = set(members), list(members)
while queue:
    for dep in nodes[queue.pop()]["deps"]:
        if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
            seen.add(dep["pkg"])
            queue.append(dep["pkg"])
lines = [f'{p["name"]} {p["version"]}: {p["license"] or "bkz. " + (p["repository"] or "paket")}'
         for p in (packages[i] for i in seen - members)]
head = "libmpv ve FFmpeg: LGPL-2.1+ (https://mpv.io, https://ffmpeg.org)\n"
(root / "THIRD_PARTY_LICENSES.txt").write_text(head + "\n".join(sorted(lines)) + "\n", encoding="utf-8", newline="\n")
print(len(lines), "paket")
