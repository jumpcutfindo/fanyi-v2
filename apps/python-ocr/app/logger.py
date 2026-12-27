import json
import sys
from .types import OutgoingLogPayload


def _write(payload: OutgoingLogPayload) -> None:
  sys.stderr.write(f"{json.dumps(payload, ensure_ascii=False)}\n")
  sys.stderr.flush()


def info(message: str) -> None:
  _write(OutgoingLogPayload(type="info", message=message))


def warn(message: str) -> None:
  _write(OutgoingLogPayload(type="warn", message=message))


def error(message: str) -> None:
  _write(OutgoingLogPayload(type="error", message=message))


def debug(message: str) -> None:
  _write(OutgoingLogPayload(type="debug", message=message))
