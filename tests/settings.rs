use eframe::egui::{Event, Key, Modifiers, os::OperatingSystem};
use snip2pin::{
    icon::{self, Variant},
    settings::{Binding, Icon, Preferences, Theme},
};

const HOST_OS: OperatingSystem = OperatingSystem::from_target_os();

#[test]
fn app_identity_and_config_directory_are_independent_of_repository_owner() {
    let dirs = directories::BaseDirs::new().expect("configuration root");
    let root = dirs.config_dir().join("Snip2Pin");
    let root = if snip2pin::LOCAL_DEV {
        root.join("dev")
    } else {
        root
    };
    assert_eq!(
        snip2pin::settings::path(),
        Some(root.join("preferences.toml"))
    );
    let plist = include_str!("../packaging/macos/Info.plist");
    assert!(plist.contains(&format!(
        "<key>CFBundleIdentifier</key><string>{}</string>",
        "io.github.Snip2Pin.Snip2Pin"
    )));
    let desktop = include_str!("../packaging/linux/io.github.Snip2Pin.Snip2Pin.desktop");
    assert!(
        desktop
            .lines()
            .any(|line| line == "StartupWMClass=io.github.Snip2Pin.Snip2Pin")
    );
    if snip2pin::LOCAL_DEV {
        assert_eq!(snip2pin::APP_NAME, "Snip2Pin Dev");
        assert_eq!(snip2pin::APP_ID, "io.github.Snip2Pin.Snip2Pin.dev");
        for locale in [
            snip2pin::i18n::Locale::English,
            snip2pin::i18n::Locale::Chinese,
        ] {
            for text in [
                snip2pin::i18n::Text::WindowTitle,
                snip2pin::i18n::Text::PermissionHelp,
                snip2pin::i18n::Text::Quit,
            ] {
                assert!(locale.text(text).contains("Snip2Pin Dev"));
            }
        }
    } else {
        assert_eq!(snip2pin::APP_NAME, "Snip2Pin");
        assert_eq!(snip2pin::APP_ID, "io.github.Snip2Pin.Snip2Pin");
    }
}

#[test]
fn recorded_shortcut_matches_physical_keys_and_exact_modifiers() {
    let modifiers = Modifiers {
        ctrl: true,
        alt: true,
        command: !cfg!(target_os = "macos"),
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
    let modifiers = if cfg!(target_os = "macos") {
        Modifiers {
            mac_cmd: true,
            command: true,
            shift: true,
            ..Default::default()
        }
    } else {
        Modifiers {
            ctrl: true,
            command: true,
            shift: true,
            ..Default::default()
        }
    };
    assert_eq!(
        Binding::from_key(Key::Num2, modifiers).expect("default keys"),
        Binding::default()
    );
}

#[test]
fn meta_shortcuts_keep_legacy_aliases_labels_and_saved_preferences() {
    use global_hotkey::hotkey::{Code, Modifiers as HotkeyModifiers};
    let directory = tempfile::tempdir().expect("isolated meta preferences");
    let path = directory.path().join("preferences.toml");
    let legacy = directory.path().join("shortcut.txt");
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
    for alias in ["super", "command", "cmd", "meta"] {
        let saved = format!("shift+{alias}+KeyK");
        std::fs::write(&legacy, &saved).expect("legacy shortcut fixture");
        let migrated = Preferences::load(&path).expect("legacy alias loads");
        assert_eq!(migrated.binding, expected);
        assert_eq!(
            std::fs::read_to_string(&legacy).expect("legacy file"),
            saved
        );
        std::fs::write(&path, format!("binding = '{saved}'\ntheme = 'dark'\n"))
            .expect("saved preferences fixture");
        let preferences = Preferences::load(&path).expect("saved alias loads");
        assert_eq!(preferences.binding, expected);
        assert_eq!(preferences.theme, Theme::Dark);
        preferences
            .save(&path)
            .expect("save compatible shortcut format");
        assert!(
            std::fs::read_to_string(&path)
                .expect("canonical preferences")
                .contains("shift+super+KeyK")
        );
        assert_eq!(Preferences::load(&path).expect("restart"), preferences);
        std::fs::remove_file(&path).expect("test next legacy alias");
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
                command: !cfg!(target_os = "macos"),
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
fn shortcut_preference_survives_restart_and_invalid_files_are_reported() {
    let directory = std::env::temp_dir().join(format!(
        "snip2pin-settings-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos()
    ));
    let path = directory.join("preferences/preferences.toml");
    assert_eq!(
        Preferences::load(&path).expect("missing uses default"),
        Preferences::default()
    );
    let first = Binding::parse("Ctrl+Alt+K").expect("valid shortcut");
    let mut preferences = Preferences {
        binding: first,
        theme: Theme::Dark,
        icon: Icon::Line,
        ..Default::default()
    };
    preferences.save(&path).expect("save");
    assert_eq!(
        Preferences::load(&path).expect("load after restart"),
        preferences
    );
    let second = Binding::parse("Ctrl+Shift+4").expect("replacement");
    preferences.binding = second;
    preferences.save(&path).expect("replace");
    assert_eq!(
        Preferences::load(&path).expect("load replacement"),
        preferences
    );
    std::fs::write(&path, "invalid").expect("fixture");
    assert!(Preferences::load(&path).is_err());
    std::fs::remove_dir_all(directory).expect("clean test preferences");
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
fn legacy_shortcut_migrates_without_being_reset_or_overwriting_old_file() {
    let directory = tempfile::tempdir().expect("temporary preferences");
    let legacy = directory.path().join("shortcut.txt");
    let path = directory.path().join("preferences.toml");
    std::fs::write(&legacy, "Ctrl+Alt+K").expect("old version fixture");
    let mut preferences = Preferences::load(&path).expect("read old shortcut");
    assert_eq!(
        preferences.binding,
        Binding::parse("Ctrl+Alt+K").expect("binding")
    );
    assert_eq!(preferences.theme, Theme::System);
    preferences.theme = Theme::Dark;
    preferences.icon = Icon::Metal;
    preferences.save(&path).expect("save new format");
    assert_eq!(Preferences::load(&path).expect("reload"), preferences);
    assert_eq!(
        std::fs::read_to_string(legacy).expect("preserved old file"),
        "Ctrl+Alt+K"
    );
}

#[test]
fn invalid_preferences_are_reported_and_missing_fields_use_defaults() {
    let directory = tempfile::tempdir().expect("temporary preferences");
    let path = directory.path().join("preferences.toml");
    for text in [
        "theme = 'unknown'",
        "icon = 'unknown'",
        "binding = 'K'",
        "theem = 'dark'",
        "theme = ",
        "theme = 'dark'\nfuture_setting = true\n",
    ] {
        std::fs::write(&path, text).expect("invalid fixture");
        assert!(Preferences::load(&path).is_err(), "{text}");
        let changed = Preferences {
            theme: Theme::Light,
            ..Preferences::default()
        };
        assert!(changed.save(&path).is_err(), "{text}");
        assert_eq!(
            std::fs::read_to_string(&path).expect("original settings"),
            text
        );
    }
    std::fs::write(&path, "theme = 'dark'\n").expect("partial preferences");
    let preferences = Preferences::load(&path).expect("default missing fields");
    assert_eq!(preferences.theme, Theme::Dark);
    assert_eq!(preferences.icon, Icon::Auto);
    assert_eq!(preferences.binding, Binding::default());
}

#[test]
fn loaded_shortcut_errors_keep_their_language_until_displayed() {
    use snip2pin::i18n::{Locale, Text};
    let directory = tempfile::tempdir().expect("isolated preferences");
    let path = directory.path().join("preferences.toml");
    for binding in ["KeyA", "Ctrl+K+L"] {
        std::fs::write(&path, format!("binding = '{binding}'\n"))
            .expect("invalid shortcut fixture");
        let error = Preferences::load(&path).expect_err("invalid shortcut");
        let expected = Text::ReadSettings.context(Binding::parse(binding).expect_err("shortcut"));
        assert_eq!(error, expected);
        assert_ne!(error.render(Locale::Chinese), error.render(Locale::English));
    }
    std::fs::write(&path, "binding = ").expect("malformed TOML fixture");
    let error = Preferences::load(&path).expect_err("TOML diagnostic");
    assert!(error.render(Locale::English).contains("TOML parse error"));
}

#[test]
fn language_defaults_migrates_and_round_trips_without_changing_other_preferences() {
    use snip2pin::i18n::Language;
    let directory = tempfile::tempdir().expect("isolated language preferences");
    let path = directory.path().join("preferences.toml");
    std::fs::write(
        &path,
        "theme = 'dark'\nicon = 'metal'\nbinding = 'Ctrl+Alt+K'\n",
    )
    .expect("previous version");
    let original = Preferences::load(&path).expect("migrate missing language");
    assert_eq!(original.language, Language::System);
    for language in [Language::English, Language::Chinese, Language::System] {
        let preferences = Preferences {
            language,
            ..original
        };
        preferences.save(&path).expect("save language");
        assert_eq!(Preferences::load(&path).expect("restart"), preferences);
    }
    std::fs::write(&path, "language = 'unknown'\n").expect("invalid language");
    assert!(Preferences::load(&path).is_err());
}
#[test]
fn recovery_shortcut_requires_exact_modifiers_and_is_reserved_for_unlocking() {
    use eframe::egui::{Event, Key, Modifiers};
    let binding = Binding::unlock_all(HOST_OS);
    let modifiers = Modifiers {
        alt: true,
        shift: true,
        ctrl: !cfg!(target_os = "macos"),
        mac_cmd: cfg!(target_os = "macos"),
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
    for modifier in if cfg!(target_os = "macos") {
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
