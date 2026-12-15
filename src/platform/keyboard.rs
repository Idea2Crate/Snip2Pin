//! Use the host reported by egui, including when running in a browser.
use eframe::egui::{self, os::OperatingSystem};
use global_hotkey::hotkey::Modifiers;

pub fn primary(os: OperatingSystem) -> Modifiers {
    if os.is_mac() {
        Modifiers::META
    } else {
        Modifiers::CONTROL
    }
}

pub fn alt_label(os: OperatingSystem) -> &'static str {
    if os.is_mac() { "Option" } else { "Alt" }
}

pub fn meta_pressed(modifiers: egui::Modifiers) -> bool {
    modifiers.mac_cmd || (modifiers.command && !modifiers.ctrl)
}

pub fn meta_label(os: OperatingSystem) -> &'static str {
    match os {
        OperatingSystem::Mac | OperatingSystem::IOS => "Command",
        OperatingSystem::Windows => "Windows",
        _ => "Super",
    }
}

pub fn modifier_labels(os: OperatingSystem, mut modifiers: egui::Modifiers) -> Vec<String> {
    let is_mac = os.is_mac();
    let names = egui::ModifierNames {
        concat: " + ",
        mac_cmd: "Command",
        mac_alt: "Alt",
        ..egui::ModifierNames::NAMES
    };
    let meta = meta_pressed(modifiers);
    modifiers.command = is_mac && meta;
    let mut parts = vec![names.format(&modifiers, is_mac)];
    if !is_mac && meta {
        parts.push(meta_label(os).into());
    }
    parts
}
