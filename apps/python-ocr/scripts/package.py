import paddlex
import importlib.metadata
import argparse
import subprocess
import sys

parser = argparse.ArgumentParser()
parser.add_argument(
  "--nvidia", action="store_true", help="Include NVIDIA CUDA and cuDNN dependencies."
)

args = parser.parse_args()

user_deps = [dist.metadata["Name"] for dist in importlib.metadata.distributions()]
# paddlex ships no type stubs and does not expose `utils` on its top-level
# package, so its attribute access is not type-checkable.
deps_all = list(paddlex.utils.deps.BASE_DEP_SPECS.keys())  # pyright: ignore[reportAttributeAccessIssue]
deps_need = [dep for dep in user_deps if dep in deps_all]

cmd = [
  "pyinstaller",
  "--name",
  "fanyi_ocr",
  "--onefile",
  "main.py",
  "--collect-data",
  "paddlex",
  "--collect-binaries",
  "paddle",
]

if args.nvidia:
  cmd += ["--collect-binaries", "nvidia"]

for dep in deps_need:
  cmd += ["--copy-metadata", dep]

print("PyInstaller command:", " ".join(cmd))

try:
  result = subprocess.run(cmd, check=True)
except subprocess.CalledProcessError as e:
  print("Installation failed:", e)
  sys.exit(1)
