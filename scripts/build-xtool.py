"""Stage the SyncReminders Xcode project for xtool 2.0 beta 2 on Linux/WSL."""

import argparse
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
PROJECT = Path("SyncReminders.xcodeproj")
PBX = PROJECT / "project.pbxproj"


def prepare(root: Path, stage: Path) -> None:
    # Only the icon and accent color are optional. Don't silently drop future assets.
    catalog = root / "SyncReminders" / "Assets.xcassets"
    allowed = {"Contents.json", "AccentColor.colorset", "AppIcon.appiconset"}
    if any(p.name not in allowed for p in catalog.iterdir()):
        raise ValueError("Review new assets in Assets.xcassets before excluding the catalog.")

    lines = (root / PBX).read_text(encoding="utf-8").splitlines(keepends=True)
    filtered = "".join(
        line for line in lines
        if "Assets.xcassets" not in line
        and not line.lstrip().startswith("ASSETCATALOG_COMPILER_")
    )
    if ".xcassets" in filtered or "folder.assetcatalog" in filtered:
        raise ValueError("The project still references an asset catalog.")

    shutil.copytree(root / "SyncReminders", stage / "SyncReminders",
                    ignore=shutil.ignore_patterns("Assets.xcassets", "build"))
    shutil.copytree(root / PROJECT, stage / PROJECT,
                    ignore=shutil.ignore_patterns("xcuserdata", "project.pbxproj"))
    (stage / PBX).write_text(filtered, encoding="utf-8")
    config = root / "xtool.yml"
    if config.is_file():
        shutil.copyfile(config, stage / config.name)
    else:
        (stage / config.name).write_text("version: 1\n", encoding="utf-8")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare-only", action="store_true",
                        help="Create the temporary project without running xtool.")
    args = parser.parse_args()
    if not args.prepare_only and not shutil.which("xtool"):
        parser.error("xtool is missing from PATH. Run this script in your configured WSL shell.")

    # Keep the build products and diagnostics available for installation and review.
    stage = Path(tempfile.mkdtemp(prefix="SyncReminders-"))
    print(f"Temporary project: {stage}", flush=True)
    prepare(ROOT, stage)
    if args.prepare_only:
        return 0
    return subprocess.run(["xtool", "dev", "build"], cwd=stage).returncode


if __name__ == "__main__":
    try:
        sys.exit(main())
    except (OSError, ValueError) as error:
        sys.exit(f"Cannot prepare or build SyncReminders: {error}")
