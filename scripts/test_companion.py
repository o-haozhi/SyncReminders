"""Run from the repository root with python3 scripts/test_companion.py -v."""

from pathlib import Path
import runpy
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

SCRIPTS = Path(__file__).resolve().parent
ROOT = SCRIPTS.parent
APP = ROOT / "SyncReminders"
BUILD = runpy.run_path(str(SCRIPTS / "build-xtool.py"))
PBX = BUILD["PBX"]


class StagingTests(unittest.TestCase):
    def test_project_copy(self):
        original = (ROOT / PBX).read_bytes()
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            BUILD["prepare"](ROOT, stage)
            project = (stage / PBX).read_text(encoding="utf-8")
            self.assertEqual(original, (ROOT / PBX).read_bytes())
            self.assertNotIn("xcassets", project)
            self.assertNotIn("ASSETCATALOG_COMPILER_", project)
            self.assertFalse((stage / APP.name / "Assets.xcassets").exists())
            self.assertEqual(project.count("PRODUCT_BUNDLE_IDENTIFIER = com.haozhi.SyncReminders;"), 2)
            self.assertEqual(project.count("INFOPLIST_FILE = SyncReminders/Info.plist;"), 2)
            sources = list(APP.rglob("*.swift"))
            self.assertIn(APP / "Services/SyncManager.swift", sources)
            for source in sources:
                self.assertIn(source.name + " in Sources", project)
            for source in sources + [APP / "Info.plist"]:
                self.assertEqual(source.read_bytes(), (stage / source.relative_to(ROOT)).read_bytes())
            config = ROOT / "xtool.yml"
            expected = config.read_bytes() if config.exists() else b"version: 1\n"
            self.assertEqual((stage / config.name).read_bytes().replace(b"\r\n", b"\n"),
                             expected.replace(b"\r\n", b"\n"))

    def test_build_runs_in_copy_and_propagates_failure(self):
        with tempfile.TemporaryDirectory() as directory, \
                patch("sys.argv", ["build-xtool.py"]), patch("shutil.which", return_value="xtool"), \
                patch("tempfile.mkdtemp", return_value=directory), patch("subprocess.run") as run:
            run.return_value.returncode = 7
            self.assertEqual(BUILD["main"](), 7)
            run.assert_called_once_with(["xtool", "dev", "build"], cwd=Path(directory))

    def test_unknown_assets_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / APP.name / "Assets.xcassets/New.imageset").mkdir(parents=True)
            with self.assertRaisesRegex(ValueError, "Review new assets"):
                BUILD["prepare"](root, root / "stage")


def stage_swift(directory):
    # Build the production coordinator against in-memory services. Keep the real
    # field checks, save, retry markers and confirmation handling in writeback.
    def read(name):
        return (APP / (name + ".swift")).read_text(encoding="utf-8")

    client = read("Services/SchoolworkClient")
    event = read("Services/EventKitService")
    writeback = event[event.index("@MainActor\nenum ReminderWriteback"):]
    start = writeback.index("let support =")
    end = writeback.index("let folder =", start)
    writeback = writeback[:start] + 'let support = URL(fileURLWithPath: ".")\n        ' + writeback[end:]
    # Linux Swift lacks CryptoKit. Use a deterministic filename for fixture credentials.
    writeback = writeback.replace('SHA256.hash(data: scope).map { String(format: "%02x", $0) }.joined()',  'scope.base64EncodedString().replacingOccurrences(of: "/", with: "_")')
    # Exercise the real v2 formatter while the networking layer is simulated.
    formatter = client[client.index("    public func formatExportText("):]
    sources = {
        "Export": "import Foundation\n\nextension SchoolworkClient {\n" + formatter.replace("public func", "func", 1),
        "SyncManager": read("Services/SyncManager").replace("import Combine", ""),
        "EventKitModels": read("Models/EventKitModels").replace("import EventKit", ""),
        "Contracts": client[:client.index("private final class ReceiverTrust")].replace("import Security", ""),
        "Writeback": event[:event.index("public actor EventKitService")].replace("import EventKit", "").replace("import CryptoKit", "") + writeback,
    }
    files = [APP / "Models/PairingConfig.swift", SCRIPTS / "CompanionTests.swift"]
    for name, source in sources.items():
        path = directory / (name + ".swift")
        path.write_text(source, encoding="utf-8")
        files.append(path)
    return files


class CompanionTests(unittest.TestCase):
    def test_swift(self):
        with tempfile.TemporaryDirectory() as directory:
            stage = Path(directory)
            files = stage_swift(stage)
            if not shutil.which("swiftc"):
                self.skipTest("Swift compiler unavailable")
            binary = stage / "companion-tests"
            subprocess.run(["swiftc", "-swift-version", "5", *files, "-o", binary], check=True)
            subprocess.run([binary], cwd=stage, check=True)


if __name__ == "__main__":
    unittest.main()
