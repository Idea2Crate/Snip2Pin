use crate::Result;
use std::{collections::BTreeMap, io};

macro_rules! app_text {
    ($template:literal) => {
        $template
    };
}

macro_rules! catalogue {
    ($($key:ident => ($en:expr, $zh:expr)),+ $(,)?) => {
        const CATALOGUE: &[(&str, [&str; 2])] = &[$((stringify!($key), [$en, $zh])),+];
    };
}

include!("../../../src/i18n/catalogue.rs");

pub(super) fn labels(key: &str) -> Result<[&'static str; 2]> {
    CATALOGUE
        .iter()
        .find_map(|&(name, labels)| (name == key).then_some(labels))
        .ok_or_else(|| format!("missing translation for {key}").into())
}

pub fn write() -> Result {
    let translations = ["en", "zh"]
        .into_iter()
        .enumerate()
        .map(|(index, language)| {
            let labels = CATALOGUE
                .iter()
                .map(|&(key, pair)| (key, pair[index]))
                .collect::<BTreeMap<_, _>>();
            (language, labels)
        })
        .collect::<BTreeMap<_, _>>();
    serde_json::to_writer(io::stdout().lock(), &translations)?;
    Ok(())
}
