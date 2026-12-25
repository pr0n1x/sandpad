"""Regression checks for provider-owned skills and generator metadata."""

from pathlib import Path
import subprocess
import tempfile
import unittest


SCRIPT = Path(__file__).resolve().parents[1] / "sync-agent-skills.py"
PROJECT_SCRATCH = SCRIPT.parent.parent / "workdir/tmp/skill-sync-tests"


class SkillSyncTests(unittest.TestCase):
    def setUp(self):
        PROJECT_SCRATCH.mkdir(parents=True, exist_ok=True)
        self.scratch = tempfile.TemporaryDirectory(dir=PROJECT_SCRATCH)
        self.addCleanup(self.scratch.cleanup)
        self.root = Path(self.scratch.name)

    def skill(self, location, name, body):
        path = self.root / location / name
        path.mkdir(parents=True)
        (path / "SKILL.md").write_text(
            f"---\nname: {name}\ndescription: Test skill\n---\n{body}\n"
        )
        return path

    def run_sync(self):
        return subprocess.run(
            ["python3", str(SCRIPT), "--root", str(self.root), "--apply"],
            capture_output=True, text=True,
        )

    def test_generated_variants_and_metadata_survive_sync(self):
        claude = self.skill(".claude/skills", "openspec-apply-change", "/opsx:apply")
        agents = self.skill(".agents/skills", "openspec-apply-change", "/openspec-apply-change")
        marker = agents.parent / ".openspec-target"
        marker.write_text("agents\n")
        portable = self.skill(".agents/skills", "portable", "Reusable skill")
        originals = {path: path.read_bytes() for path in
                     (claude / "SKILL.md", agents / "SKILL.md", marker)}
        for repeat in range(2):
            with self.subTest(repeat=repeat):
                result = self.run_sync()
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                for path, content in originals.items():
                    self.assertEqual(path.read_bytes(), content)
                self.assertFalse(claude.is_symlink())
                self.assertFalse(agents.is_symlink())
                self.assertEqual((self.root / ".claude/skills/portable").resolve(), portable)

    def test_opencode_skill_moves_to_shared_without_a_link_back(self):
        generated = self.skill(".opencode/skills", "openspec-propose", "/opsx-propose")
        installed = self.skill(".opencode/skills", "installed", "Reusable skill")
        result = self.run_sync()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        shared = self.root / ".agents/skills/installed"
        self.assertTrue((shared / "SKILL.md").is_file())
        self.assertFalse(shared.is_symlink())
        self.assertEqual((self.root / ".claude/skills/installed").resolve(), shared)
        self.assertFalse(installed.exists() or installed.is_symlink())
        self.assertTrue(generated.is_dir())
        self.assertFalse(generated.is_symlink())

    def test_provider_symlinks_block_all_mutations(self):
        for location in (".claude/skills", ".agents/skills", ".codex/skills", ".opencode/skills"):
            with self.subTest(location=location):
                target = self.skill("targets", "openspec-explore", "Provider build")
                link = self.root / location / "openspec-explore"
                link.parent.mkdir(parents=True, exist_ok=True)
                link.symlink_to(target, target_is_directory=True)
                portable = self.skill(".agents/skills", "pending", "Reusable skill")
                result = self.run_sync()
                self.assertEqual(result.returncode, 1)
                self.assertIn("provider-owned skill must be a real directory", result.stdout)
                self.assertTrue(link.is_symlink())
                self.assertFalse((self.root / ".claude/skills/pending").exists())
                self.assertTrue(portable.is_dir())
                link.unlink()
                (target / "SKILL.md").unlink()
                target.rmdir()
                (portable / "SKILL.md").unlink()
                portable.rmdir()


if __name__ == "__main__":
    unittest.main()
