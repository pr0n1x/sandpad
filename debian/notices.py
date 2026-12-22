"""Collect notices from the dependency sources shipped in the source tarball."""
from pathlib import Path
import tomllib

for manifest in sorted(Path("vendor").glob("*/Cargo.toml")):
    with manifest.open("rb") as source:
        package = tomllib.load(source)["package"]
    crate = manifest.parent
    print(f"\n=== {package['name']} {package['version']} ===")
    print(package.get("license", package.get("license-file", "")))
    print(package.get("repository", ""))
    for author in package.get("authors", []):
        print(author)
    for path in sorted(crate.iterdir()):
        if path.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")) and path.is_file():
            print(f"\n{path.name}\n")
            print(path.read_text(errors="replace"))
