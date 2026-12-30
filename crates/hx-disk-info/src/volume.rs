//! What LVM and dm-crypt tell only root.

use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::tool::{find_tool, run_tool};

const COLUMNS: &str = "lv_name,vg_name,segtype,data_percent,vg_size,vg_free,pv_count";

/// A logical volume and the group it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalVolume {
    /// Its name.
    pub name: String,
    /// The name of its volume group.
    pub group: String,
    /// How it is laid out, such as `linear` or `thin`.
    pub layout: String,
    /// Percent of a thin volume, pool or snapshot that is in use.
    pub data_percent: Option<String>,
    /// The size of the group in bytes.
    pub group_size: u64,
    /// What is not given to any volume yet.
    pub group_free: u64,
    /// How many physical volumes the group has.
    pub group_devices: u64,
}

/// How an opened encrypted device works.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Encryption {
    /// The name of the opened device.
    pub name: String,
    /// The cipher, such as `aes-xts-plain64`.
    pub cipher: String,
    /// The length of the key in bits.
    pub key_bits: Option<u64>,
}

/// Why LVM or dm-crypt said nothing.
#[derive(Debug, thiserror::Error)]
pub enum VolumeError {
    /// Its program is not installed.
    #[error("{0} is not installed")]
    Missing(&'static str),
    /// It could not be started.
    #[error("cannot run {tool}")]
    Run {
        /// The program.
        tool: &'static str,
        /// Why not.
        source: std::io::Error,
    },
    /// It said why not, or something else than a report.
    #[error("{tool} failed: {message}")]
    Refused {
        /// The program.
        tool: &'static str,
        /// What it said.
        message: String,
    },
}

/// Asks LVM about the logical volume at `path`.
///
/// # Errors
///
/// Fails when `lvs` is missing or refuses, which it does without root.
pub fn read_volume(path: &Path) -> Result<LogicalVolume, VolumeError> {
    let format = ["--reportformat", "json", "--units", "b", "--nosuffix"];
    let path = path.to_string_lossy();
    let output = run("lvs", &[&format[..], &["-o", COLUMNS, &path]].concat())?;
    parse_volume(&output).ok_or_else(|| VolumeError::Refused {
        tool: "lvs",
        message: "it does not know the volume".to_string(),
    })
}

/// Asks dm-crypt about the opened device `name`.
///
/// # Errors
///
/// Fails when `cryptsetup` is missing or refuses, which it does without root.
pub fn read_encryption(name: &str) -> Result<Encryption, VolumeError> {
    let output = run("cryptsetup", &["status", name])?;
    parse_encryption(name, &output).ok_or_else(|| VolumeError::Refused {
        tool: "cryptsetup",
        message: "it names no cipher".to_string(),
    })
}

fn run(tool: &'static str, args: &[&str]) -> Result<String, VolumeError> {
    let path = find_tool(tool).ok_or(VolumeError::Missing(tool))?;
    let output = run_tool(&path, args).map_err(|source| VolumeError::Run { tool, source })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let last = stderr.lines().rfind(|line| !line.trim().is_empty());
    Err(VolumeError::Refused {
        tool,
        message: last.map_or_else(|| output.status.to_string(), |line| line.trim().to_string()),
    })
}

fn parse_volume(output: &str) -> Option<LogicalVolume> {
    let report: Value = serde_json::from_str(output).ok()?;
    let volume = report.pointer("/report/0/lv/0")?;
    let text = |key: &str| volume.get(key)?.as_str().map(str::to_string);
    let number = |key: &str| text(key)?.parse().ok();
    Some(LogicalVolume {
        name: text("lv_name")?,
        group: text("vg_name")?,
        layout: text("segtype")?,
        data_percent: text("data_percent").filter(|percent| !percent.is_empty()),
        group_size: number("vg_size")?,
        group_free: number("vg_free")?,
        group_devices: number("pv_count")?,
    })
}

fn parse_encryption(name: &str, output: &str) -> Option<Encryption> {
    let field = |key: &str| {
        let mut lines = output.lines().filter_map(|line| line.split_once(':'));
        let (_, value) = lines.find(|(name, _)| name.trim() == key)?;
        Some(value.trim().to_string())
    };
    Some(Encryption {
        name: name.to_string(),
        cipher: field("cipher")?,
        key_bits: field("keysize").and_then(|size| size.split(' ').next()?.parse().ok()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_of_lvs_is_read() {
        let output = r#"{"report": [{"lv": [{"lv_name":"root", "vg_name":"my-vg",
            "segtype":"linear", "data_percent":"", "vg_size":"1000", "vg_free":"20",
            "pv_count":"1"}]}], "log": []}"#;
        let volume = parse_volume(output).unwrap();
        assert_eq!(volume.group, "my-vg");
        assert_eq!(volume.data_percent, None);
        assert_eq!((volume.group_size, volume.group_free), (1000, 20));
        assert_eq!(parse_volume(r#"{"report": [{"lv": []}]}"#), None);
    }

    #[test]
    fn the_status_of_cryptsetup_is_read() {
        let output = "/dev/mapper/luks is active and is in use.\n  type:    LUKS2\n  \
                      cipher:  aes-xts-plain64\n  keysize: 512 [bits]\n";
        let encryption = parse_encryption("luks", output).unwrap();
        assert_eq!(encryption.cipher, "aes-xts-plain64");
        assert_eq!(encryption.key_bits, Some(512));
        assert_eq!(parse_encryption("luks", "is inactive.\n"), None);
    }
}
