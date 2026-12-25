use std::str::FromStr;
use std::sync::{Arc, Mutex};

use tauri::{AppHandle, Manager, State};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutEvent, ShortcutState};

/// Invoked when a registered binding's shortcut is pressed while enabled.
pub type KeybindAction = Arc<dyn Fn() + Send + Sync + 'static>;

trait ShortcutBackend: Send + Sync {
    fn register(&self, shortcut: Shortcut) -> Result<(), String>;
    fn unregister(&self, shortcut: Shortcut) -> Result<(), String>;
}

struct TauriShortcutBackend {
    app: AppHandle,
}

impl ShortcutBackend for TauriShortcutBackend {
    fn register(&self, shortcut: Shortcut) -> Result<(), String> {
        self.app
            .global_shortcut()
            .register(shortcut)
            .map_err(|error| error.to_string())
    }

    fn unregister(&self, shortcut: Shortcut) -> Result<(), String> {
        self.app
            .global_shortcut()
            .unregister(shortcut)
            .map_err(|error| error.to_string())
    }
}

/// Normalized accelerator string and the parsed plugin shortcut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedKeybind {
    pub accelerator: String,
    pub shortcut: Shortcut,
}

#[derive(Clone)]
struct KeybindEntry {
    binding_id: String,
    stored: String,
    shortcut: Shortcut,
    registered: bool,
    action: KeybindAction,
}

#[derive(Default)]
struct KeybindState {
    disabled: bool,
    entries: Vec<KeybindEntry>,
}

/// Generic runtime for global shortcut registration and dispatch.
pub struct KeybindService {
    backend: Box<dyn ShortcutBackend>,
    operations: Mutex<()>,
    state: Mutex<KeybindState>,
}

impl KeybindService {
    pub fn new(app: AppHandle) -> Self {
        Self::with_backend(TauriShortcutBackend { app })
    }

    fn with_backend(backend: impl ShortcutBackend + 'static) -> Self {
        Self {
            backend: Box::new(backend),
            operations: Mutex::new(()),
            state: Mutex::new(KeybindState::default()),
        }
    }

    /// Returns the stored keybind strings for active registrations.
    pub fn used_keybinds(&self) -> Vec<String> {
        let state = self.state.lock().expect("keybind state lock poisoned");
        let mut used = Vec::new();
        for entry in &state.entries {
            if !used.contains(&entry.stored) {
                used.push(entry.stored.clone());
            }
        }
        used
    }

    /// Registers a keybind under an opaque binding id, rejecting invalid or
    /// duplicate shortcuts before anything is persisted by the caller.
    pub fn register(&self, id: &str, raw: &str, action: KeybindAction) -> Result<(), String> {
        let normalized = normalize_keybind(raw)?;
        let _operation = self
            .operations
            .lock()
            .expect("keybind operations lock poisoned");

        let disabled = {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            if state.entries.iter().any(|entry| entry.binding_id == id) {
                return Err(format!("keybind binding `{id}` is already registered"));
            }
            if find_conflict(&state.entries, id, raw, normalized.shortcut).is_some() {
                return Err(format!("Keybind {raw} is already in use"));
            }

            let disabled = state.disabled;
            state.entries.push(KeybindEntry {
                binding_id: id.to_string(),
                stored: raw.to_string(),
                shortcut: normalized.shortcut,
                registered: !disabled,
                action,
            });
            disabled
        };

        if disabled {
            return Ok(());
        }

        if let Err(error) = self.backend.register(normalized.shortcut) {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            state.entries.retain(|entry| entry.binding_id != id);
            return Err(format!("failed to register keybind `{raw}`: {error}"));
        }

        Ok(())
    }

    /// Replaces the binding for an id, registering it if it did not exist.
    pub fn replace(&self, id: &str, raw: &str, action: KeybindAction) -> Result<(), String> {
        let normalized = normalize_keybind(raw)?;
        let shortcut = normalized.shortcut;
        let _operation = self
            .operations
            .lock()
            .expect("keybind operations lock poisoned");

        let (old_entry, disabled) = {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            if find_conflict(&state.entries, id, raw, shortcut).is_some() {
                return Err(format!("Keybind {raw} is already in use"));
            }
            let old_entry = state
                .entries
                .iter()
                .position(|entry| entry.binding_id == id)
                .map(|index| state.entries.remove(index));
            let disabled = state.disabled;
            (old_entry, disabled)
        };

        let old_shortcut = old_entry.as_ref().map(|entry| entry.shortcut);
        let old_registered = old_entry.as_ref().is_some_and(|entry| entry.registered);
        let old_stored = old_entry
            .as_ref()
            .map(|entry| entry.stored.clone())
            .unwrap_or_default();

        let same_active = old_registered && old_shortcut == Some(shortcut);
        let registered = if same_active {
            true
        } else {
            if old_registered {
                if let Some(old_shortcut) = old_shortcut {
                    if let Err(error) = self.backend.unregister(old_shortcut) {
                        self.restore_entry(old_entry);
                        return Err(format!(
                            "failed to unregister keybind `{old_stored}`: {error}"
                        ));
                    }
                }
            }

            if disabled {
                false
            } else {
                if let Err(error) = self.backend.register(shortcut) {
                    if old_registered {
                        if let Some(old_shortcut) = old_shortcut {
                            let _ = self.backend.register(old_shortcut);
                        }
                    }
                    self.restore_entry(old_entry);
                    return Err(format!("failed to register keybind `{raw}`: {error}"));
                }
                true
            }
        };

        let mut state = self.state.lock().expect("keybind state lock poisoned");
        state.entries.push(KeybindEntry {
            binding_id: id.to_string(),
            stored: raw.to_string(),
            shortcut,
            registered,
            action,
        });

        Ok(())
    }

    /// Removes a binding and unregisters its active shortcut.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let _operation = self
            .operations
            .lock()
            .expect("keybind operations lock poisoned");
        let entry = {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            let Some(index) = state
                .entries
                .iter()
                .position(|entry| entry.binding_id == id)
            else {
                return Ok(());
            };
            state.entries.remove(index)
        };

        if entry.registered {
            if let Err(error) = self.backend.unregister(entry.shortcut) {
                let message = format!("failed to unregister keybind `{}`: {error}", entry.stored);
                self.restore_entry(Some(entry));
                return Err(message);
            }
        }

        Ok(())
    }

    /// Unregisters custom shortcuts while keeping their definitions.
    pub fn disable(&self) {
        let _operation = self
            .operations
            .lock()
            .expect("keybind operations lock poisoned");
        let shortcuts = {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            if state.disabled {
                return;
            }
            state.disabled = true;
            let mut shortcuts = Vec::new();
            for entry in &mut state.entries {
                if entry.registered {
                    entry.registered = false;
                    shortcuts.push((entry.binding_id.clone(), entry.shortcut));
                }
            }
            shortcuts
        };

        for (binding_id, shortcut) in shortcuts {
            if let Err(error) = self.backend.unregister(shortcut) {
                eprintln!("failed to disable keybind for binding `{binding_id}`: {error}");
            }
        }
    }

    /// Re-registers custom shortcuts after a disable, idempotently.
    pub fn enable(&self) {
        let _operation = self
            .operations
            .lock()
            .expect("keybind operations lock poisoned");
        let shortcuts = {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            if !state.disabled {
                return;
            }
            state.disabled = false;
            state
                .entries
                .iter()
                .filter(|entry| !entry.registered)
                .map(|entry| (entry.binding_id.clone(), entry.shortcut))
                .collect::<Vec<_>>()
        };

        for (binding_id, shortcut) in shortcuts {
            match self.backend.register(shortcut) {
                Ok(()) => {
                    let mut state = self.state.lock().expect("keybind state lock poisoned");
                    if let Some(entry) = state
                        .entries
                        .iter_mut()
                        .find(|entry| entry.binding_id == binding_id)
                    {
                        entry.registered = true;
                    }
                }
                Err(error) => {
                    eprintln!("failed to enable keybind for binding `{binding_id}`: {error}");
                }
            }
        }
    }

    /// Returns the action bound to a shortcut while keybinds are enabled.
    pub fn action_for_shortcut(&self, shortcut: &Shortcut) -> Option<KeybindAction> {
        let state = self.state.lock().expect("keybind state lock poisoned");
        if state.disabled {
            return None;
        }
        state
            .entries
            .iter()
            .find(|entry| entry.shortcut == *shortcut)
            .map(|entry| entry.action.clone())
    }

    fn restore_entry(&self, entry: Option<KeybindEntry>) {
        if let Some(entry) = entry {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            state.entries.push(entry);
        }
    }
}

fn find_conflict<'a>(
    entries: &'a [KeybindEntry],
    binding_id: &str,
    stored: &str,
    shortcut: Shortcut,
) -> Option<&'a KeybindEntry> {
    entries.iter().find(|entry| {
        entry.binding_id != binding_id && (entry.stored == stored || entry.shortcut == shortcut)
    })
}

/// Converts a stored renderer keybind string into a plugin accelerator.
pub fn normalize_keybind(raw: &str) -> Result<NormalizedKeybind, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("invalid keybind `{raw}`: keybind is empty"));
    }

    let mut has_control = false;
    let mut has_command_or_control = false;
    let mut has_shift = false;
    let mut has_alt = false;
    let mut has_super = false;
    let mut key = None;

    for raw_token in trimmed.split('+') {
        let token = raw_token.trim();
        if token.is_empty() {
            return Err(format!("invalid keybind `{raw}`: empty token around `+`"));
        }
        let upper = token.to_ascii_uppercase();

        match upper.as_str() {
            "CTRL" | "CONTROL" => {
                ensure_no_key(key.is_some(), raw, token)?;
                has_control = true;
            }
            "SHIFT" => {
                ensure_no_key(key.is_some(), raw, token)?;
                has_shift = true;
            }
            "ALT" | "OPTION" => {
                ensure_no_key(key.is_some(), raw, token)?;
                has_alt = true;
            }
            "META" | "SUPER" | "CMD" | "COMMAND" | "WIN" | "WINDOWS" => {
                ensure_no_key(key.is_some(), raw, token)?;
                has_super = true;
            }
            "COMMANDORCONTROL" | "CMDORCTRL" | "CMDORCONTROL" | "COMMANDORCTRL" => {
                ensure_no_key(key.is_some(), raw, token)?;
                has_command_or_control = true;
            }
            _ => {
                if key.is_some() {
                    return Err(format!(
                        "invalid keybind `{raw}`: expected exactly one non-modifier key"
                    ));
                }
                key = Some(key_name(&upper));
            }
        }
    }

    let key = key.ok_or_else(|| {
        format!("invalid keybind `{raw}`: expected modifier keys followed by one non-modifier key")
    })?;

    let mut parts = Vec::with_capacity(6);
    if has_control {
        parts.push("Control".to_string());
    }
    if has_command_or_control {
        parts.push("CommandOrControl".to_string());
    }
    if has_alt {
        parts.push("Alt".to_string());
    }
    if has_shift {
        parts.push("Shift".to_string());
    }
    if has_super {
        parts.push("Super".to_string());
    }
    parts.push(key);

    let accelerator = parts.join("+");
    let shortcut = Shortcut::from_str(&accelerator)
        .map_err(|error| format!("unsupported keybind `{raw}`: {error}"))?;
    Ok(NormalizedKeybind {
        accelerator,
        shortcut,
    })
}

fn ensure_no_key(has_key: bool, raw: &str, token: &str) -> Result<(), String> {
    if has_key {
        return Err(format!(
            "invalid keybind `{raw}`: modifier `{token}` must come before the key"
        ));
    }
    Ok(())
}

fn key_name(upper: &str) -> String {
    match upper {
        "SPACE" => "Space".to_string(),
        "ENTER" => "Enter".to_string(),
        "TAB" => "Tab".to_string(),
        "ESC" | "ESCAPE" => "Escape".to_string(),
        "BACKSPACE" => "Backspace".to_string(),
        "DELETE" => "Delete".to_string(),
        "INSERT" => "Insert".to_string(),
        "HOME" => "Home".to_string(),
        "END" => "End".to_string(),
        "PAGEUP" => "PageUp".to_string(),
        "PAGEDOWN" => "PageDown".to_string(),
        "UP" | "ARROWUP" => "ArrowUp".to_string(),
        "DOWN" | "ARROWDOWN" => "ArrowDown".to_string(),
        "LEFT" | "ARROWLEFT" => "ArrowLeft".to_string(),
        "RIGHT" | "ARROWRIGHT" => "ArrowRight".to_string(),
        "CAPSLOCK" => "CapsLock".to_string(),
        "NUMLOCK" => "NumLock".to_string(),
        "SCROLLLOCK" => "ScrollLock".to_string(),
        "PRINTSCREEN" => "PrintScreen".to_string(),
        "PAUSE" | "PAUSEBREAK" => "Pause".to_string(),
        ";" => "Semicolon".to_string(),
        "," => "Comma".to_string(),
        "." => "Period".to_string(),
        "/" => "Slash".to_string(),
        "\\" => "Backslash".to_string(),
        "[" => "BracketLeft".to_string(),
        "]" => "BracketRight".to_string(),
        "'" => "Quote".to_string(),
        "`" => "Backquote".to_string(),
        "-" => "Minus".to_string(),
        "=" => "Equal".to_string(),
        _ => upper.to_string(),
    }
}

/// Handles a plugin shortcut event by invoking the binding's action.
pub fn handle_shortcut_event(app: &AppHandle, shortcut: &Shortcut, event: ShortcutEvent) {
    if event.state != ShortcutState::Pressed {
        return;
    }
    let action = app
        .try_state::<KeybindService>()
        .and_then(|keybinds| keybinds.action_for_shortcut(shortcut));
    if let Some(action) = action {
        action();
    }
}

#[tauri::command]
pub fn get_used_keybinds(keybinds: State<'_, KeybindService>) -> Vec<String> {
    keybinds.used_keybinds()
}

#[tauri::command]
pub async fn enable_keybinds(keybinds: State<'_, KeybindService>) -> Result<(), String> {
    keybinds.enable();
    Ok(())
}

#[tauri::command]
pub async fn disable_keybinds(keybinds: State<'_, KeybindService>) -> Result<(), String> {
    keybinds.disable();
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use tauri_plugin_global_shortcut::Shortcut;

    use super::{normalize_keybind, KeybindAction, KeybindService, ShortcutBackend};

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum BackendCall {
        Register(Shortcut),
        Unregister(Shortcut),
    }

    #[derive(Default)]
    struct FakeBackendState {
        calls: Mutex<Vec<BackendCall>>,
        fail_next_register: AtomicBool,
        fail_next_unregister: AtomicBool,
    }

    #[derive(Clone, Default)]
    struct FakeBackend {
        state: Arc<FakeBackendState>,
    }

    impl FakeBackend {
        fn calls(&self) -> Vec<BackendCall> {
            self.state
                .calls
                .lock()
                .expect("fake backend calls lock poisoned")
                .clone()
        }

        fn fail_next_register(&self) {
            self.state.fail_next_register.store(true, Ordering::Relaxed);
        }

        fn fail_next_unregister(&self) {
            self.state
                .fail_next_unregister
                .store(true, Ordering::Relaxed);
        }
    }

    impl ShortcutBackend for FakeBackend {
        fn register(&self, shortcut: Shortcut) -> Result<(), String> {
            self.state
                .calls
                .lock()
                .expect("fake backend calls lock poisoned")
                .push(BackendCall::Register(shortcut));
            if self.state.fail_next_register.swap(false, Ordering::Relaxed) {
                return Err("register failed".to_string());
            }
            Ok(())
        }

        fn unregister(&self, shortcut: Shortcut) -> Result<(), String> {
            self.state
                .calls
                .lock()
                .expect("fake backend calls lock poisoned")
                .push(BackendCall::Unregister(shortcut));
            if self
                .state
                .fail_next_unregister
                .swap(false, Ordering::Relaxed)
            {
                return Err("unregister failed".to_string());
            }
            Ok(())
        }
    }

    fn fake_service() -> (KeybindService, FakeBackend) {
        let backend = FakeBackend::default();
        let service = KeybindService::with_backend(backend.clone());
        (service, backend)
    }

    fn shortcut(raw: &str) -> Shortcut {
        normalize_keybind(raw).expect("valid test keybind").shortcut
    }

    fn tracking_action(counter: &Arc<AtomicUsize>) -> KeybindAction {
        let counter = Arc::clone(counter);
        Arc::new(move || {
            counter.fetch_add(1, Ordering::Relaxed);
        })
    }

    #[test]
    fn when_registering_conflicting_keybinds_then_only_the_first_is_registered() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("first", "Ctrl + Shift + A", tracking_action(&counter))
            .expect("first keybind should register");

        let same_raw = service.register("second", "Ctrl + Shift + A", tracking_action(&counter));
        let same_shortcut = service.register("third", "Ctrl+Shift+A", tracking_action(&counter));

        assert!(same_raw.is_err());
        assert!(same_shortcut.is_err());
        assert_eq!(
            backend.calls(),
            vec![BackendCall::Register(shortcut("Ctrl + Shift + A"))]
        );
    }

    #[test]
    fn when_replacing_a_keybind_then_old_is_unregistered_and_new_action_dispatches() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Ctrl + Shift + A", tracking_action(&counter))
            .expect("initial keybind should register");

        service
            .replace("mail", "Ctrl + Alt + B", tracking_action(&counter))
            .expect("replacement should register");

        let action = service
            .action_for_shortcut(&shortcut("Ctrl + Alt + B"))
            .expect("new action should be available");
        action();
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_none());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Ctrl + Shift + A")),
                BackendCall::Unregister(shortcut("Ctrl + Shift + A")),
                BackendCall::Register(shortcut("Ctrl + Alt + B")),
            ]
        );
    }

    #[test]
    fn when_replacing_fails_to_register_then_previous_keybind_is_restored() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Ctrl + Shift + A", tracking_action(&counter))
            .expect("initial keybind should register");
        backend.fail_next_register();

        let result = service.replace("mail", "Ctrl + Alt + B", tracking_action(&counter));

        assert!(result.is_err());
        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_some());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Ctrl + Shift + A")),
                BackendCall::Unregister(shortcut("Ctrl + Shift + A")),
                BackendCall::Register(shortcut("Ctrl + Alt + B")),
                BackendCall::Register(shortcut("Ctrl + Shift + A")),
            ]
        );
    }

    #[test]
    fn when_backend_rejects_registration_then_binding_is_not_kept() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        backend.fail_next_register();

        let result = service.register("mail", "Ctrl + Shift + A", tracking_action(&counter));

        assert!(result.is_err());
        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_none());
        assert!(service.used_keybinds().is_empty());
    }

    #[test]
    fn when_disabling_and_enabling_keybinds_then_registration_and_actions_toggle() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Ctrl + Shift + A", tracking_action(&counter))
            .expect("initial keybind should register");

        service.disable();
        service.disable();
        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_none());
        service.enable();
        service.enable();

        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_some());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Ctrl + Shift + A")),
                BackendCall::Unregister(shortcut("Ctrl + Shift + A")),
                BackendCall::Register(shortcut("Ctrl + Shift + A")),
            ]
        );
    }

    #[test]
    fn when_removing_a_binding_then_shortcut_is_unregistered_and_forgotten() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Ctrl + Shift + A", tracking_action(&counter))
            .expect("initial keybind should register");

        service.remove("mail").expect("remove should succeed");

        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_none());
        assert!(service.used_keybinds().is_empty());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Ctrl + Shift + A")),
                BackendCall::Unregister(shortcut("Ctrl + Shift + A")),
            ]
        );
    }

    #[test]
    fn when_unregistering_removed_binding_fails_then_binding_is_restored() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Ctrl + Shift + A", tracking_action(&counter))
            .expect("initial keybind should register");
        backend.fail_next_unregister();

        let result = service.remove("mail");

        assert!(result.is_err());
        assert!(service
            .action_for_shortcut(&shortcut("Ctrl + Shift + A"))
            .is_some());
        assert_eq!(
            service.used_keybinds(),
            vec!["Ctrl + Shift + A".to_string()]
        );
    }

    #[test]
    fn when_normalizing_ui_keybinds_then_aliases_and_spacing_are_mapped() {
        let ctrl_shift = normalize_keybind("Ctrl + Shift + A").expect("valid keybind");
        let meta_space = normalize_keybind("Meta + Space").expect("valid keybind");
        let control_enter = normalize_keybind("control+enter").expect("valid keybind");

        assert_eq!(ctrl_shift.accelerator, "Control+Shift+A");
        assert_eq!(meta_space.accelerator, "Super+Space");
        assert_eq!(control_enter.accelerator, "Control+Enter");
    }

    #[test]
    fn when_normalizing_invalid_keybinds_then_clear_errors_are_returned() {
        let missing_key = normalize_keybind("Ctrl + Shift").expect_err("modifier-only keybind");
        let unsupported_key = normalize_keybind("Ctrl + Foo").expect_err("unknown key");
        let empty_token = normalize_keybind("Ctrl + ").expect_err("empty token");

        assert!(missing_key.contains("non-modifier key"));
        assert!(unsupported_key.contains("unsupported keybind"));
        assert!(empty_token.contains("empty token"));
    }
}
