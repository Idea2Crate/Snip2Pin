use eframe::egui::{Event, Key, Modifiers, os::OperatingSystem};
use snip2pin::{
    icon::{self, Variant},
    settings::{Binding, Preferences},
};

#[cfg(not(target_arch = "wasm32"))]
mod desktop;

const HOST_OS: OperatingSystem = OperatingSystem::from_target_os();

#[test]
fn recorded_shortcut_matches_physical_keys_and_exact_modifiers() {
    let modifiers = Modifiers {
        ctrl: true,
        alt: true,
        command: !HOST_OS.is_mac(),
        ..Default::default()
    };
    let binding = Binding::from_key(Key::K, modifiers).expect("valid binding");
    let event = Event::Key {
        key: Key::J,
        physical_key: Some(Key::K),
        pressed: true,
        repeat: false,
        modifiers,
    };
    assert!(binding.matches(&event));
    let extra = Event::Key {
        key: Key::K,
        physical_key: Some(Key::K),
        pressed: true,
        repeat: false,
        modifiers: Modifiers {
            shift: true,
            ..modifiers
        },
    };
    assert!(!binding.matches(&extra));
    assert_eq!(
        Binding::parse(&binding.0.to_string()).expect("round trip"),
        binding
    );
}

#[test]
fn typing_keys_and_malformed_shortcuts_are_rejected() {
    for input in ["K", "Shift+K", "Ctrl+K+L", "Ctrl+", ""] {
        assert!(Binding::parse(input).is_err(), "{input}");
    }
    let modifiers = Modifiers {
        ctrl: !HOST_OS.is_mac(),
        mac_cmd: HOST_OS.is_mac(),
        command: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        Binding::from_key(Key::Num2, modifiers).expect("default keys"),
        Binding::default()
    );
}

#[test]
fn meta_shortcuts_use_compatible_names_and_platform_labels() {
    use global_hotkey::hotkey::{Code, Modifiers as HotkeyModifiers};
    let expected = Binding::parse("Meta+Shift+K").expect("meta shortcut");
    assert_eq!(
        expected.0.mods,
        HotkeyModifiers::META | HotkeyModifiers::SHIFT
    );
    assert_eq!(expected.0.key, Code::KeyK);
    assert_eq!(String::from(expected), "shift+super+KeyK");
    for (os, label) in [
        (OperatingSystem::Mac, "Shift + Command + K"),
        (OperatingSystem::Windows, "Shift + Windows + K"),
        (OperatingSystem::Nix, "Shift + Super + K"),
    ] {
        assert_eq!(expected.label(os), label);
    }
}

#[test]
fn meta_and_control_recording_match_distinct_physical_shortcuts() {
    for (modifiers, text) in [
        (
            Modifiers {
                mac_cmd: true,
                command: true,
                ..Default::default()
            },
            "Meta+K",
        ),
        (
            Modifiers {
                ctrl: true,
                command: !HOST_OS.is_mac(),
                ..Default::default()
            },
            "Ctrl+K",
        ),
        (
            Modifiers {
                ctrl: true,
                mac_cmd: true,
                command: true,
                ..Default::default()
            },
            "Ctrl+Meta+K",
        ),
    ] {
        let binding = Binding::parse(text).expect("expected shortcut");
        assert_eq!(
            Binding::from_key(Key::K, modifiers).expect("recorded"),
            binding
        );
        let event = Event::Key {
            key: Key::J,
            physical_key: Some(Key::K),
            pressed: true,
            repeat: false,
            modifiers,
        };
        assert!(binding.matches(&event));
        assert_eq!(
            Binding::parse(&String::from(binding)).expect("round trip"),
            binding
        );
    }
    assert_ne!(Binding::parse("Meta+K"), Binding::parse("Ctrl+K"));
}

#[test]
fn expanded_keys_round_trip_without_changing_physical_key_mapping() {
    for (key, code) in [
        (Key::Equals, "Equal"),
        (Key::OpenBracket, "BracketLeft"),
        (Key::CloseBracket, "BracketRight"),
        (Key::Backtick, "Backquote"),
        (Key::IntlBackslash, "IntlBackslash"),
        (Key::BrowserBack, "BrowserBack"),
        (Key::Copy, "Copy"),
        (Key::Cut, "Cut"),
        (Key::Paste, "Paste"),
        (Key::F25, "F25"),
        (Key::F35, "F35"),
    ] {
        let expected = Binding::parse(&format!("Ctrl+{code}")).expect("supported code");
        assert_eq!(
            Binding::from_key(key, Modifiers::CTRL).expect("record"),
            expected
        );
        assert_eq!(
            Binding::parse(&String::from(expected)).expect("reload"),
            expected
        );
    }
    for code in [
        "IntlRo",
        "NumpadEqual",
        "LaunchApp1",
        "KeyboardLayoutSelect",
        "F35",
    ] {
        let binding = Binding::parse(&format!("Ctrl+{code}")).expect("extended key");
        assert_eq!(
            Binding::parse(&String::from(binding)).expect("reload"),
            binding
        );
        assert_eq!(binding.label(HOST_OS), format!("Ctrl + {code}"));
    }
}

#[test]
fn icon_assets_render_at_small_and_large_sizes() {
    for variant in [Variant::Line, Variant::Metal] {
        for size in [16, 64, 1024] {
            let image = icon::render(variant, size).expect("valid artwork");
            assert_eq!(image.dimensions(), (size, size));
            assert_eq!(image.get_pixel(0, 0).0[3], 0);
            assert!(image.pixels().any(|pixel| pixel.0[3] == 255));
        }
    }
    assert_eq!(icon::status().expect("status PNG").dimensions(), (32, 32));
}

#[test]
fn system_theme_changes_update_actual_egui_colors_and_automatic_icon() {
    use eframe::egui;
    use snip2pin::ui::launcher::BrandIcon;

    let ctx = egui::Context::default();
    let mut icon = BrandIcon::default();
    let preferences = Preferences::default();
    preferences.apply_appearance(&ctx, snip2pin::i18n::Locale::English);
    for (system_theme, dark, expected) in [
        (None, false, Variant::Line),
        (Some(egui::Theme::Dark), true, Variant::Metal),
        (Some(egui::Theme::Light), false, Variant::Line),
    ] {
        let mut output = ctx.run_ui(
            egui::RawInput {
                system_theme,
                ..Default::default()
            },
            |ui| {
                assert_eq!(ui.visuals().dark_mode, dark);
                let (variant, _) = icon.update(ui.ctx(), preferences.icon).unwrap().unwrap();
                assert_eq!(variant, expected);
            },
        );
        output.textures_delta.clear();
    }
}

#[test]
fn recovery_shortcut_requires_exact_modifiers_and_is_reserved_for_unlocking() {
    let binding = Binding::unlock_all(HOST_OS);
    let modifiers = Modifiers {
        alt: true,
        shift: true,
        ctrl: !HOST_OS.is_mac(),
        mac_cmd: HOST_OS.is_mac(),
        command: true,
    };
    let event = |modifiers, repeat| Event::Key {
        key: Key::L,
        physical_key: Some(Key::L),
        pressed: true,
        repeat,
        modifiers,
    };
    assert!(binding.matches(&event(modifiers, false)));
    assert!(!binding.matches(&event(modifiers, true)));
    assert!(!binding.matches(&event(
        Modifiers {
            shift: false,
            ..modifiers
        },
        false
    )));
    assert!(!binding.matches(&event(
        Modifiers {
            alt: false,
            ..modifiers
        },
        false
    )));
    assert!(binding.validate_capture(HOST_OS).is_err());
    assert!(Binding::default().validate_capture(HOST_OS).is_ok());
    for modifier in if HOST_OS.is_mac() {
        ["super", "command", "meta"]
    } else {
        ["control", "ctrl", "Ctrl"]
    } {
        let loaded =
            Binding::parse(&format!("{modifier}+alt+shift+KeyL")).expect("saved recovery alias");
        assert_eq!(loaded, binding);
        assert!(loaded.validate_capture(HOST_OS).is_err());
    }
}
