use snip2pin::i18n::{Message, Text};
use std::path::PathBuf;

pub(super) fn path(_: &str) -> Result<PathBuf, Message> {
    let dirs = directories::BaseDirs::new().ok_or(Text::NoConfigDirectory)?;
    Ok(dirs.config_dir().join("autostart/snip2pin.desktop"))
}

pub(super) fn entry(executable: &str) -> Result<Vec<u8>, Message> {
    if executable.contains(['\n', '\r', '=']) {
        return Err(Text::InvalidStartupPath.into());
    }
    let mut escaped = String::new();
    for character in executable.chars() {
        match character {
            '\\' => escaped.push_str("\\\\\\\\"),
            '"' | '$' | '`' => {
                escaped.push_str("\\\\");
                escaped.push(character);
            }
            '%' => escaped.push_str("%%"),
            other => escaped.push(other),
        }
    }
    Ok(format!("[Desktop Entry]\nType=Application\nName=Snip2Pin\nExec=\"{escaped}\" --background\nTerminal=false\n").into_bytes())
}

#[test]
fn desktop_entry_escapes_field_codes_and_rejects_newlines() {
    let data = entry("/opt/100%/Snip2Pin").unwrap();
    assert!(
        String::from_utf8(data)
            .unwrap()
            .contains("/opt/100%%/Snip2Pin")
    );
    assert!(entry("/opt/foo\nExec=bar").is_err());
}
