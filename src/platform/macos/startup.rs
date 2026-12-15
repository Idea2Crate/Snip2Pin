use snip2pin::i18n::{Message, Text};
use std::path::{Path, PathBuf};

pub(super) fn path(executable: &str) -> Result<PathBuf, Message> {
    if !Path::new(executable)
        .ancestors()
        .any(|path| path.extension().is_some_and(|ext| ext == "app"))
    {
        return Err(Text::InstallFirst.into());
    }
    let dirs = directories::BaseDirs::new().ok_or(Text::NoConfigDirectory)?;
    Ok(dirs
        .home_dir()
        .join("Library/LaunchAgents")
        .join(format!("{}.plist", snip2pin::APP_ID)))
}

pub(super) fn entry(executable: &str) -> Result<Vec<u8>, Message> {
    let mut fields = plist::Dictionary::new();
    fields.insert("Label".into(), snip2pin::APP_ID.into());
    fields.insert(
        "ProgramArguments".into(),
        plist::Value::Array(vec![executable.into(), "--background".into()]),
    );
    fields.insert(
        "AssociatedBundleIdentifiers".into(),
        plist::Value::Array(vec![snip2pin::APP_ID.into()]),
    );
    fields.insert("RunAtLoad".into(), true.into());
    fields.insert("ProcessType".into(), "Interactive".into());
    let mut data = Vec::new();
    plist::Value::Dictionary(fields)
        .to_writer_xml(&mut data)
        .map_err(|error| error.to_string())?;
    Ok(data)
}

#[test]
fn launch_agent_preserves_executable_and_background_argument() {
    let data = entry("/Applications/A&B.app/Contents/MacOS/snip2pin").unwrap();
    let value = plist::Value::from_reader_xml(data.as_slice()).expect("valid plist");
    let args = value.as_dictionary().expect("dictionary")["ProgramArguments"]
        .as_array()
        .expect("argv");
    assert_eq!(
        args[0].as_string(),
        Some("/Applications/A&B.app/Contents/MacOS/snip2pin")
    );
    assert_eq!(args[1].as_string(), Some("--background"));
}
