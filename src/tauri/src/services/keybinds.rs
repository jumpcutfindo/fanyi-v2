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
        let shortcut = parse_keybind(raw)?;
        let _operation = self
            .operations
            .lock()
            .expect("keybind operations lock poisoned");

        let disabled = {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            if state.entries.iter().any(|entry| entry.binding_id == id) {
                return Err(format!("keybind binding `{id}` is already registered"));
            }
            if find_conflict(&state.entries, id, raw, shortcut).is_some() {
                return Err(format!("Keybind {raw} is already in use"));
            }

            let disabled = state.disabled;
            state.entries.push(KeybindEntry {
                binding_id: id.to_string(),
                stored: raw.to_string(),
                shortcut,
                registered: !disabled,
                action,
            });
            disabled
        };

        if disabled {
            log::trace!("registered keybind `{raw}` for binding `{id}` (keybinds disabled)");
            return Ok(());
        }

        if let Err(error) = self.backend.register(shortcut) {
            let mut state = self.state.lock().expect("keybind state lock poisoned");
            state.entries.retain(|entry| entry.binding_id != id);
            return Err(format!("failed to register keybind `{raw}`: {error}"));
        }

        log::trace!("registered keybind `{raw}` for binding `{id}`");
        Ok(())
    }

    /// Replaces the binding for an id, registering it if it did not exist.
    pub fn replace(&self, id: &str, raw: &str, action: KeybindAction) -> Result<(), String> {
        let shortcut = parse_keybind(raw)?;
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

        log::trace!("replaced keybind `{raw}` for binding `{id}`");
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

        log::trace!("removed keybind for binding `{id}`");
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
                log::error!("failed to disable keybind for binding `{binding_id}`: {error}");
            }
        }
        log::trace!("disabled keybinds");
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
                    log::error!("failed to enable keybind for binding `{binding_id}`: {error}");
                }
            }
        }
        log::trace!("enabled keybinds");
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

fn parse_keybind(raw: &str) -> Result<Shortcut, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("invalid keybind `{raw}`: keybind is empty"));
    }
    Shortcut::from_str(trimmed).map_err(|error| format!("unsupported keybind `{raw}`: {error}"))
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

    use super::{KeybindAction, KeybindService, ShortcutBackend};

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
        raw.parse().expect("valid test keybind")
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
            .register("first", "Control+Shift+A", tracking_action(&counter))
            .expect("first keybind should register");

        let same_raw = service.register("second", "Control+Shift+A", tracking_action(&counter));
        let same_shortcut =
            service.register("third", "Control + Shift + A", tracking_action(&counter));

        assert!(same_raw.is_err());
        assert!(same_shortcut.is_err());
        assert_eq!(
            backend.calls(),
            vec![BackendCall::Register(shortcut("Control+Shift+A"))]
        );
    }

    #[test]
    fn when_replacing_a_keybind_then_old_is_unregistered_and_new_action_dispatches() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Control+Shift+A", tracking_action(&counter))
            .expect("initial keybind should register");

        service
            .replace("mail", "Control+Alt+B", tracking_action(&counter))
            .expect("replacement should register");

        let action = service
            .action_for_shortcut(&shortcut("Control+Alt+B"))
            .expect("new action should be available");
        action();
        assert_eq!(counter.load(Ordering::Relaxed), 1);
        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_none());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Control+Shift+A")),
                BackendCall::Unregister(shortcut("Control+Shift+A")),
                BackendCall::Register(shortcut("Control+Alt+B")),
            ]
        );
    }

    #[test]
    fn when_replacing_fails_to_register_then_previous_keybind_is_restored() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Control+Shift+A", tracking_action(&counter))
            .expect("initial keybind should register");
        backend.fail_next_register();

        let result = service.replace("mail", "Control+Alt+B", tracking_action(&counter));

        assert!(result.is_err());
        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_some());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Control+Shift+A")),
                BackendCall::Unregister(shortcut("Control+Shift+A")),
                BackendCall::Register(shortcut("Control+Alt+B")),
                BackendCall::Register(shortcut("Control+Shift+A")),
            ]
        );
    }

    #[test]
    fn when_backend_rejects_registration_then_binding_is_not_kept() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        backend.fail_next_register();

        let result = service.register("mail", "Control+Shift+A", tracking_action(&counter));

        assert!(result.is_err());
        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_none());
        assert!(service.used_keybinds().is_empty());
    }

    #[test]
    fn when_disabling_and_enabling_keybinds_then_registration_and_actions_toggle() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Control+Shift+A", tracking_action(&counter))
            .expect("initial keybind should register");

        service.disable();
        service.disable();
        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_none());
        service.enable();
        service.enable();

        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_some());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Control+Shift+A")),
                BackendCall::Unregister(shortcut("Control+Shift+A")),
                BackendCall::Register(shortcut("Control+Shift+A")),
            ]
        );
    }

    #[test]
    fn when_removing_a_binding_then_shortcut_is_unregistered_and_forgotten() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Control+Shift+A", tracking_action(&counter))
            .expect("initial keybind should register");

        service.remove("mail").expect("remove should succeed");

        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_none());
        assert!(service.used_keybinds().is_empty());
        assert_eq!(
            backend.calls(),
            vec![
                BackendCall::Register(shortcut("Control+Shift+A")),
                BackendCall::Unregister(shortcut("Control+Shift+A")),
            ]
        );
    }

    #[test]
    fn when_unregistering_removed_binding_fails_then_binding_is_restored() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));
        service
            .register("mail", "Control+Shift+A", tracking_action(&counter))
            .expect("initial keybind should register");
        backend.fail_next_unregister();

        let result = service.remove("mail");

        assert!(result.is_err());
        assert!(service
            .action_for_shortcut(&shortcut("Control+Shift+A"))
            .is_some());
        assert_eq!(service.used_keybinds(), vec!["Control+Shift+A".to_string()]);
    }

    #[test]
    fn when_registering_an_unsupported_keybind_then_backend_is_not_called() {
        let (service, backend) = fake_service();
        let counter = Arc::new(AtomicUsize::new(0));

        let result = service.register("mail", "Control+Hyper+K", tracking_action(&counter));

        assert!(result.is_err());
        assert!(service.used_keybinds().is_empty());
        assert!(backend.calls().is_empty());
    }
}
