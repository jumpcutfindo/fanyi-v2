# ADR 0004: Screenshot handoff for global shortcut triggers

Status: Accepted (implemented in Stage 2, S2-4).

## Context

Global shortcut presses originate in the Rust/Tauri process, not the renderer,
so the renderer cannot initiate the capture with an ordinary request. The PNG
must be captured when the hotkey is pressed, not later when the UI asks for it.
Tauri events are JSON-only and fire-and-forget, so binary screenshots should
not be serialized into an event payload (base64 overhead and extra copies).
Rapid presses of the same shortcut must also not overwrite each other.

## Decision

- On a matching shortcut, Rust captures the preset screenshot immediately at
  xcap's native resolution, stores the PNG bytes in a short-lived,
  consume-once map keyed by a UUID token, and emits
  `trigger-screenshot-with-preset` with `{ presetId, token }`.
- The renderer listens for the event and pulls the raw PNG bytes by calling
  `take_triggered_screenshot(token)`, which removes the token before returning
  a `tauri::ipc::Response`.
- Pending tokens expire after 60 seconds and the map is capped at 16 entries,
  evicting the oldest.
- `services/screenshot_handoff.rs` is a transport handoff, not a processing
  queue; the renderer creates the translation tab and owns later OCR and
  translation processing.
- Electron keeps its direct event payload path, with a consume-once preload
  token adapter so the shared renderer contract stays the same.

## Consequences

- Events stay small JSON; binary screenshots cross IPC once through a raw
  response and are never base64-encoded in an event.
- The renderer still gets request/response semantics for the bytes through the
  `invoke` promise, while the hotkey itself is a backend-originated push.
- Overlapping triggers are independent and may arrive out of order; the map is
  not FIFO and does no processing.
- Missing, expired, or reused tokens produce a clear error instead of stale
  bytes; abandoned captures are bounded by the TTL and capacity limit.
