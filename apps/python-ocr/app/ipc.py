import io
import json
import sys
from .types import DATA_LINE_PREFIX, OutgoingDataPayload


def configure_utf8_stdio() -> None:
  """Configures the standard streams to use UTF-8 without replacing them."""
  for stream in (sys.stdin, sys.stdout, sys.stderr):
    if isinstance(stream, io.TextIOWrapper):
      stream.reconfigure(encoding="utf-8")


def write_and_send(data: OutgoingDataPayload) -> None:
  """Writes one sentinel-prefixed JSON line to stdout and flushes it."""
  sys.stdout.write(f"{DATA_LINE_PREFIX}{json.dumps(data, ensure_ascii=False)}\n")
  sys.stdout.flush()
