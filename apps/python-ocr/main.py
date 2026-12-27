import json
import os
import sys
from typing import Any, TextIO
from app.utils import handle_pyinstaller_folders
from app.ipc import configure_utf8_stdio, write_and_send
from app.processor import Processor
from app import logger
from app.types import OutgoingModelReadyPayload, PROTOCOL_VERSION


def start(processor: Any, in_stream: TextIO) -> None:
  logger.info("Processor ready to accept commands")
  write_and_send(
    OutgoingModelReadyPayload(action="model_ready", protocol=PROTOCOL_VERSION)
  )

  for line in in_stream:
    stripped = line.strip()
    if not stripped:
      continue

    try:
      payload = json.loads(stripped)
      processor.process(payload["action"], payload)
    except Exception as e:
      logger.error(f"Failed to process payload: {e}")


def main():
  configure_utf8_stdio()

  # On start, immediately try to fix leaked temp folders
  handle_pyinstaller_folders()

  # Prefer OCR_PUBLIC_PATH, which is outside app.asar in packaged builds, and keep
  # PUBLIC_PATH as a fallback for older callers and standalone development.
  public_path = os.environ.get("OCR_PUBLIC_PATH") or os.environ.get("PUBLIC_PATH")
  user_data_path = os.environ.get("USER_DATA_PATH")

  if public_path is None or user_data_path is None:
    raise RuntimeError(
      "OCR_PUBLIC_PATH (or PUBLIC_PATH) and USER_DATA_PATH environment variables are required"
    )

  logger.info("Setting up processor...")
  processor = Processor(public_path, user_data_path)

  start(processor, sys.stdin)


if __name__ == "__main__":
  main()
