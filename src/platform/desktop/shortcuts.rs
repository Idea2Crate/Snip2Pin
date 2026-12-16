use super::global_shortcuts_supported;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

use eframe::egui::os::OperatingSystem;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use snip2pin::i18n::{Message, Text};
use snip2pin::settings::Binding;

pub struct Shortcut {
    manager: GlobalHotKeyManager,
    key: Option<HotKey>,
    recovery: Option<HotKey>,
    active_id: Arc<AtomicU64>,
}

impl Shortcut {
    pub fn capture_registered(&self) -> bool {
        self.key.is_some()
    }
    pub fn register(
        binding: Binding,
        os: OperatingSystem,
        on_shortcut: impl Fn(u32) + Send + Sync + 'static,
    ) -> Result<(Self, Option<Message>), Message> {
        if !global_shortcuts_supported() {
            return Err(Text::WaylandShortcut.into());
        }
        let manager = GlobalHotKeyManager::new().map_err(|error| error.to_string())?;
        // Independent registration: a conflict must never disable the other
        // shortcut, especially the recovery path for inaccessible locked pins.
        let (key, recovery, warning) = register_shortcuts(binding, os, |key| {
            manager.register(key).map_err(|error| error.to_string())
        });
        let active_id = Arc::new(AtomicU64::new(
            key.map_or(u64::MAX, |key| u64::from(key.id())),
        ));
        let handler_id = active_id.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed
                && (recovery.is_some_and(|key| event.id == key.id())
                    || u64::from(event.id) == handler_id.load(Ordering::Acquire))
            {
                on_shortcut(event.id);
            }
        }));
        Ok((
            Self {
                manager,
                key,
                recovery,
                active_id,
            },
            warning,
        ))
    }

    pub fn replace(&mut self, binding: Binding, os: OperatingSystem) -> Result<(), Message> {
        binding.validate_capture(os)?;
        let key = binding.0;
        if Some(key) == self.key {
            return Ok(());
        }
        // Register first so a conflict leaves the existing shortcut working.
        self.manager
            .register(key)
            .map_err(|error| Text::ShortcutError.with(error))?;
        if let Some(previous) = self.key
            && let Err(error) = self.manager.unregister(previous)
        {
            let _ = self.manager.unregister(key);
            return Err(Text::UpdateShortcutError.with(error));
        }
        self.key = Some(key);
        self.active_id.store(u64::from(key.id()), Ordering::Release);
        Ok(())
    }
}

impl Drop for Shortcut {
    fn drop(&mut self) {
        for key in [self.key, self.recovery].into_iter().flatten() {
            let _ = self.manager.unregister(key);
        }
        GlobalHotKeyEvent::set_event_handler(None::<fn(GlobalHotKeyEvent)>);
    }
}

fn register_shortcuts(
    binding: Binding,
    os: OperatingSystem,
    mut register: impl FnMut(HotKey) -> Result<(), String>,
) -> (Option<HotKey>, Option<HotKey>, Option<Message>) {
    let mut warnings = Vec::new();
    let capture = binding
        .validate_capture(os)
        .and_then(|()| register(binding.0).map_err(|error| Text::ShortcutError.with(error)));
    let key = match capture {
        Ok(()) => Some(binding.0),
        Err(error) => {
            warnings.push(error);
            None
        }
    };
    let recovery = Binding::unlock_all(os).0;
    let recovery = match register(recovery) {
        Ok(()) => Some(recovery),
        Err(error) => {
            warnings.push(Text::UnlockShortcutError.with(error));
            None
        }
    };
    let warning = (!warnings.is_empty()).then_some(Message::Combined(warnings));
    (key, recovery, warning)
}

#[cfg(test)]
mod shortcut_tests {

    #[test]
    fn registration_conflicts_never_disable_the_other_shortcut() {
        use super::*;
        let os = OperatingSystem::default();
        for (capture_fails, recovery_fails) in
            [(false, false), (false, true), (true, false), (true, true)]
        {
            let mut attempted = Vec::new();
            let (capture, recovery, warning) = register_shortcuts(Binding::default(), os, |key| {
                attempted.push(key);
                if (key == Binding::default().0 && capture_fails)
                    || (key == Binding::unlock_all(os).0 && recovery_fails)
                {
                    Err("generated conflict".into())
                } else {
                    Ok(())
                }
            });
            assert_eq!(attempted, [Binding::default().0, Binding::unlock_all(os).0]);
            assert_eq!(capture.is_none(), capture_fails);
            assert_eq!(recovery.is_none(), recovery_fails);
            assert_eq!(warning.is_some(), capture_fails || recovery_fails);
            if capture_fails && recovery_fails {
                let Message::Combined(errors) = warning.expect("both failures") else {
                    panic!("typed failures")
                };
                assert_eq!(errors.len(), 2);
            }
        }
    }
}
