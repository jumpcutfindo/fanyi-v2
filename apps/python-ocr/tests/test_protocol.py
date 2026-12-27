import io
import json
import sys
from unittest.mock import MagicMock

import main
from app import logger
from app.ipc import write_and_send
from app.types import DATA_LINE_PREFIX


def test_write_and_send_writes_one_sentinel_prefixed_utf8_line(monkeypatch):
  output = io.StringIO()
  monkeypatch.setattr(sys, "stdout", output)

  write_and_send({"action": "error", "message": "模型加载失败"})

  expected = f'{DATA_LINE_PREFIX}{{"action": "error", "message": "模型加载失败"}}\n'
  assert output.getvalue() == expected


def test_logger_writes_json_lines_to_stderr_and_leaves_stdout_untouched(monkeypatch):
  stdout = io.StringIO()
  stderr = io.StringIO()
  monkeypatch.setattr(sys, "stdout", stdout)
  monkeypatch.setattr(sys, "stderr", stderr)

  logger.warn("模型加载较慢")

  assert json.loads(stderr.getvalue()) == {"type": "warn", "message": "模型加载较慢"}
  assert stdout.getvalue() == ""


def test_start_emits_protocol_2_model_ready_before_processing_commands(monkeypatch):
  stdout = io.StringIO()
  monkeypatch.setattr(sys, "stdout", stdout)
  monkeypatch.setattr(sys, "stderr", io.StringIO())
  processor = MagicMock()
  command = {"action": "run_ocr", "image_path": "screenshot.png"}
  in_stream = io.StringIO(f"{json.dumps(command)}\n")

  main.start(processor, in_stream)

  first_line = stdout.getvalue().splitlines()[0]
  assert first_line == f'{DATA_LINE_PREFIX}{{"action": "model_ready", "protocol": 2}}'
  processor.process.assert_called_once_with("run_ocr", command)


def test_start_logs_malformed_command_and_keeps_reading(monkeypatch):
  stderr = io.StringIO()
  monkeypatch.setattr(sys, "stdout", io.StringIO())
  monkeypatch.setattr(sys, "stderr", stderr)
  processor = MagicMock()
  command = {"action": "exit"}
  main.start(processor, io.StringIO(f"not json\n\n{json.dumps(command)}\n"))

  log_lines = [json.loads(line) for line in stderr.getvalue().splitlines()]

  assert log_lines[1]["type"] == "error"
  assert processor.process.call_args.args == ("exit", command)
