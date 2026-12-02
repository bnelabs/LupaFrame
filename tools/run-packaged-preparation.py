"""Run a bundled preparation script with the app's signed native extensions."""

import importlib.util
import json
from pathlib import Path
import runpy
import sys


class BundledExtensions:
    def __init__(self, script_directory):
        with (script_directory / "scan-extensions.json").open(encoding="utf-8") as source:
            self.extensions = json.load(source)
        self.frameworks = script_directory.parents[1] / "Frameworks"

    def find_spec(self, fullname, path=None, target=None):
        filename = self.extensions.get(fullname)
        if filename is not None:
            return importlib.util.spec_from_file_location(fullname, self.frameworks / filename)
        return None


if __name__ == "__main__":
    sys.meta_path.insert(0, BundledExtensions(Path(__file__).resolve().parent))
    sys.argv = sys.argv[1:]
    runpy.run_path(sys.argv[0], run_name="__main__")
