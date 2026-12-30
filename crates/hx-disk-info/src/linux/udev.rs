use std::collections::HashMap;
use std::fs;
use std::path::Path;

/// What udev has found out about a device.
#[derive(Default)]
pub struct Properties(HashMap<String, String>);

impl Properties {
    pub fn read(database: &Path, number: &str) -> Self {
        let file = database.join(format!("b{number}"));
        let text = fs::read(file).unwrap_or_default();
        Self::parse(&String::from_utf8_lossy(&text))
    }

    fn parse(text: &str) -> Self {
        let lines = text.lines().filter_map(|line| line.strip_prefix("E:"));
        Self(
            lines
                .filter_map(|line| line.split_once('='))
                .map(|(key, value)| (key.to_string(), value.trim().to_string()))
                .collect(),
        )
    }

    pub fn text(&self, key: &str) -> Option<String> {
        self.0.get(key).filter(|value| !value.is_empty()).cloned()
    }

    pub fn number(&self, key: &str) -> Option<u64> {
        self.0.get(key)?.parse().ok()
    }
}
