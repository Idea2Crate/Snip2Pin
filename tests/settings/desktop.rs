use snip2pin::settings::{Binding, Icon, Preferences, Theme};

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
    let plist = include_str!("../../packaging/macos/Info.plist");
    assert!(plist.contains(&format!(
        "<key>CFBundleIdentifier</key><string>{}</string>",
        "io.github.Snip2Pin.Snip2Pin"
    )));
    let desktop = include_str!("../../packaging/linux/io.github.Snip2Pin.Snip2Pin.desktop");
    assert!(
        desktop
            .lines()
            .any(|line| line == "StartupWMClass=io.github.Snip2Pin.Snip2Pin")
    );
    if snip2pin::LOCAL_DEV {
        assert_eq!(snip2pin::APP_NAME, "Snip2Pin Dev");
        assert_eq!(snip2pin::APP_ID, "io.github.Snip2Pin.Snip2Pin.dev");
    } else {
        assert_eq!(snip2pin::APP_NAME, "Snip2Pin");
        assert_eq!(snip2pin::APP_ID, "io.github.Snip2Pin.Snip2Pin");
    }
}

#[test]
fn meta_shortcut_aliases_survive_migration_and_restart() {
    let directory = tempfile::tempdir().expect("isolated meta preferences");
    let path = directory.path().join("preferences.toml");
    let legacy = directory.path().join("shortcut.txt");
    let expected = Binding::parse("Meta+Shift+K").expect("meta shortcut");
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
fn shortcut_preference_survives_restart_and_invalid_files_are_reported() {
    let directory = tempfile::tempdir().expect("temporary preferences");
    let path = directory.path().join("preferences/preferences.toml");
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
fn invalid_shortcut_in_preferences_returns_a_structured_error() {
    use snip2pin::i18n::Text;
    let directory = tempfile::tempdir().expect("isolated preferences");
    let path = directory.path().join("preferences.toml");
    for binding in ["KeyA", "Ctrl+K+L"] {
        std::fs::write(&path, format!("binding = '{binding}'\n"))
            .expect("invalid shortcut fixture");
        let error = Preferences::load(&path).expect_err("invalid shortcut");
        let expected = Text::ReadSettings.context(Binding::parse(binding).expect_err("shortcut"));
        assert_eq!(error, expected);
    }
    std::fs::write(&path, "binding = ").expect("malformed TOML fixture");
    assert!(Preferences::load(&path).is_err());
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
