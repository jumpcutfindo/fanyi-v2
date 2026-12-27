from typing import Final, List, Literal, TypedDict, Union

PROTOCOL_VERSION: Final = 2
DATA_LINE_PREFIX: Final = "@fanyi:"


class OcrResultItem(TypedDict):
  coordinates: List[List[int]]
  text: str
  confidence: float


class OcrResult(TypedDict):
  results: List[OcrResultItem]
  segmented_text: List[str]


class OutgoingLogPayload(TypedDict):
  type: Literal["debug", "info", "error", "warn"]
  message: str


class OutgoingModelReadyPayload(TypedDict):
  action: Literal["model_ready"]
  protocol: int


class OutgoingOcrResultPayload(TypedDict):
  action: Literal["ocr_result"]
  data: OcrResult


class OutgoingErrorPayload(TypedDict):
  action: Literal["error"]
  message: str


OutgoingDataPayload = Union[
  OutgoingOcrResultPayload, OutgoingModelReadyPayload, OutgoingErrorPayload
]
