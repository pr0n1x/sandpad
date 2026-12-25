#!/usr/bin/env python3
"""Share reviewed portable project skills. Preview by default; use --apply to write.

Claude uses relative links to .agents/skills, which Codex and opencode discover
directly. A portable skill installed into .opencode/skills is moved to
.agents/skills and gets no link back: opencode would only load it twice.
A skill vendored with a submodule (stacx) is itself a relative link in .agents/skills
into that checkout; it is read through the link and never copied or normalized.
Provider builds must be excluded with --skip; conflicting copies are never replaced.
Original duplicate directories are retained under workdir/tmp/skill-sync/.
"""

import argparse
import os
from pathlib import Path
import tempfile

# These installed skills contain provider-specific instructions or runtime settings.
PROVIDER_SKILLS = set()
# OpenSpec generates separate skills and command wrappers for each provider.
PROVIDER_PREFIXES = ("source-command-", "openspec-")
# Only text resources should have installation paths normalized.
TEXT_SUFFIXES = {".md", ".py", ".js", ".mjs", ".cjs", ".sh", ".json", ".toml", ".yaml", ".yml"}


def normalized(path, name):
    data = path.read_bytes()
    if path.suffix not in TEXT_SUFFIXES:
        return data
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return data
    for prefix in ("~/.codex/skills/", "~/.claude/skills/", ".codex/skills/", ".claude/skills/",
                   ".opencode/skills/"):
        text = text.replace(prefix, ".agents/skills/")
    return text.encode("utf-8")


def files(directory):
    result = {}
    for path in directory.rglob("*"):
        if path.is_symlink():
            raise ValueError(f"nested symlink requires manual review: {path}")
        if path.is_file():
            result[path.relative_to(directory)] = path
    return result


def signature(directory, name):
    return {rel: (normalized(path, name), path.stat().st_mode & 0o111)
            for rel, path in files(directory).items()}


def synchronize(root, apply, skip):
    shared = root / ".agents/skills"
    claude = root / ".claude/skills"
    legacy = root / ".codex/skills"
    opencode = root / ".opencode/skills"
    locations = (shared, claude, legacy, opencode)
    names = sorted({entry.name for directory in locations if directory.is_dir()
                    for entry in directory.iterdir()
                    if directory != shared or entry.is_dir() or entry.is_symlink()})
    plans = []
    errors = []
    for name in names:
        entries = [directory / name for directory in locations
                   if (directory / name).exists() or (directory / name).is_symlink()]
        if name in PROVIDER_SKILLS | skip or name.startswith(PROVIDER_PREFIXES):
            for entry in entries:
                if entry.is_symlink():
                    errors.append(f"provider-owned skill must be a real directory: {entry}")
            print(f"Skip provider-specific skill: {name}")
            continue
        canonical = shared / name
        try:
            for entry in entries:
                if entry.is_symlink():
                    if not entry.is_dir() or entry.resolve() != canonical.resolve():
                        raise ValueError(f"unexpected symlink: {entry}")
                elif not entry.is_dir() or not (entry / "SKILL.md").is_file():
                    raise ValueError(f"not a skill directory: {entry}")
            vendored = canonical.is_symlink()
            source = canonical if vendored else next(entry for entry in entries if not entry.is_symlink())
            expected = signature(source, name)
            for entry in entries:
                if not entry.is_symlink() and signature(entry, name) != expected:
                    raise ValueError(f"different copies of {name}; reconcile them before syncing")
            duplicates = [entry for entry in entries if not entry.is_symlink() and entry != canonical]
            edits = [] if vendored else [rel for rel, path in files(source).items()
                                         if normalized(path, name) != path.read_bytes()]
            if not canonical.exists() or duplicates or edits or not (claude / name).exists():
                plans.append((name, source, duplicates, edits))
                print(f"Share {name}: canonical .agents/skills/{name}, Claude symlink")
        except (ValueError, StopIteration, OSError) as error:
            errors.append(str(error) or f"no canonical directory for {name}")
    if errors:
        for error in errors:
            print(f"ERROR: {error}")
        print("No changes applied; resolve conflicts or exclude provider-specific skills with --skip.")
        return 1
    if not apply:
        print(f"Preview: {len(plans)} skill(s) need synchronization. Use --apply after reviewing portability.")
        return 0
    if not plans:
        print("Skills are already synchronized.")
        return 0
    shared.mkdir(parents=True, exist_ok=True)
    claude.mkdir(parents=True, exist_ok=True)
    backup_root = root / "workdir/tmp/skill-sync"
    backup_root.mkdir(parents=True, exist_ok=True)
    backup = Path(tempfile.mkdtemp(prefix="originals-", dir=backup_root))
    for name, source, duplicates, edits in plans:
        canonical = shared / name
        if not canonical.exists():
            source.rename(canonical)
            duplicates.remove(source)
        for rel in edits:
            path = canonical / rel
            path.write_bytes(normalized(path, name))
        for entry in duplicates:
            destination = backup / entry.relative_to(root)
            destination.parent.mkdir(parents=True, exist_ok=True)
            entry.rename(destination)
        links = [claude / name]
        if legacy / name in duplicates or source == legacy / name:
            links.append(legacy / name)
        for entry in links:
            if not entry.is_symlink():
                entry.symlink_to(os.path.relpath(canonical, entry.parent), target_is_directory=True)
            if entry.resolve() != canonical.resolve() or not (entry / "SKILL.md").is_file():
                raise ValueError(f"invalid skill link: {entry}")
    print(f"Synchronized {len(plans)} skill(s). Duplicate originals retained in {backup.relative_to(root)}")
    return 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--apply", action="store_true", help="apply the reviewed synchronization plan")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent,
                        help="repository root (defaults to this script's repository)")
    parser.add_argument("--skip", action="append", default=[], metavar="SKILL",
                        help="exclude an additional provider-specific skill (repeatable)")
    args = parser.parse_args()
    try:
        return synchronize(args.root.resolve(), args.apply, set(args.skip))
    except (OSError, ValueError) as error:
        parser.exit(1, f"Skill sync failed: {error}\n")


if __name__ == "__main__":
    raise SystemExit(main())
