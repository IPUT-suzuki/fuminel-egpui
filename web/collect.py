"""Collect the gallery index and the exact Rust demos used in this build."""
import json
from pathlib import Path
import re
import sys

pages = Path(__file__).resolve().parents[1] / "examples/gallery/pages"
out = Path(sys.argv[1])
(out / "examples").mkdir(exist_ok=True)
index = (pages / "mod.rs").read_text().split("pub const PAGES:", 1)[1]
# Skip desktop-only entries using the same guard as Rust.
index = re.sub(r'#\[cfg\(not\(target_arch = "wasm32"\)\)\]\s*Page\s*\{[^}]+\},', '', index)
rows = re.findall(r'Page\s*\{\s*name: "([^"]+)",\s*slug: "([\w-]+)",\s*build: (\w+)::build,?\s*\}', index)
if not rows or len(rows) != index.count('slug:') or len(set(r[1] for r in rows)) != len(rows):
    raise ValueError("Expected a unique name, slug and builder for every demo")
slugs = {slug for _, slug, _ in rows}
for old in (out / "examples").glob("*.rs"):
    if old.stem not in slugs:
        old.unlink()
for _, slug, module in rows:
    (out / "examples" / (slug + ".rs")).write_bytes((pages / (module + ".rs")).read_bytes())
(out / "pages.json").write_text(json.dumps([dict(name=n,slug=s) for n,s,_ in rows]))
print(f"{len(rows)} demos")
