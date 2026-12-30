use std::path::PathBuf;

use anyhow::Context;
use hx_disk_info::Drive;
use inquire::ui::RenderConfig;

use super::render::{format_capacity, medium_name};
use crate::ui::listing::column_width;
use crate::ui::paint::Paint;

/// What the user answered.
pub enum Choice {
    Drive(PathBuf),
    Cancelled,
    Interrupted,
}

pub fn ask_drive(drives: &[Drive], paint: Paint) -> anyhow::Result<Choice> {
    let colors = if paint.is_colored() {
        RenderConfig::default_colored()
    } else {
        RenderConfig::empty()
    };
    let answer = inquire::Select::new("Which drive?", rows(drives))
        .with_page_size(15)
        .with_render_config(colors)
        .raw_prompt();
    match answer {
        Ok(row) => {
            let drive = drives.get(row.index).context("no such drive")?;
            Ok(Choice::Drive(drive.path.clone()))
        }
        Err(inquire::InquireError::OperationCanceled) => Ok(Choice::Cancelled),
        Err(inquire::InquireError::OperationInterrupted) => Ok(Choice::Interrupted),
        Err(err) => Err(err).context("cannot ask for a drive"),
    }
}

/// The error message when hx may not ask.
pub fn refusal(drives: &[Drive], json: bool) -> String {
    let paths: Vec<String> = drives
        .iter()
        .map(|drive| drive.path.display().to_string())
        .collect();
    let reason = if json {
        "--json does not ask"
    } else {
        "not running in a terminal"
    };
    format!("{reason}, so name a device: {}", paths.join(", "))
}

fn rows(drives: &[Drive]) -> Vec<String> {
    let cells: Vec<[String; 4]> = drives
        .iter()
        .map(|drive| {
            let names = [drive.model.as_deref(), drive.bus.as_deref()];
            let names: Vec<&str> = names.into_iter().flatten().collect();
            [
                drive.path.display().to_string(),
                medium_name(drive).to_string(),
                drive.size.map_or_else(String::new, format_capacity),
                names.join(", "),
            ]
        })
        .collect();
    let pw = column_width("", cells.iter().map(|[path, ..]| path));
    let mw = column_width("", cells.iter().map(|[_, medium, ..]| medium));
    let sw = column_width("", cells.iter().map(|[_, _, size, _]| size));
    cells
        .iter()
        .map(|[path, medium, size, names]| {
            format!("{path:<pw$}  {medium:<mw$}  {size:>sw$}  {names}")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use hx_disk_info::Medium;

    fn drives() -> [Drive; 2] {
        [
            Drive {
                path: "/dev/nvme0n1".into(),
                size: Some(2_000_398_934_016),
                medium: Some(Medium::Ssd),
                model: Some("Samsung SSD 990 PRO 2TB".into()),
                bus: Some("NVMe".into()),
                ..Drive::default()
            },
            Drive {
                path: "/dev/sda".into(),
                size: Some(500_107_862_016),
                medium: Some(Medium::Hdd),
                bus: Some("USB".into()),
                ..Drive::default()
            },
        ]
    }

    #[test]
    fn each_drive_is_one_aligned_row() {
        assert_eq!(
            rows(&drives()),
            [
                "/dev/nvme0n1  SSD      2.0 TB (1.8 TiB)  Samsung SSD 990 PRO 2TB, NVMe",
                "/dev/sda      HDD  500.1 GB (465.8 GiB)  USB",
            ]
        );
    }

    #[test]
    fn a_script_learns_the_names() {
        for json in [true, false] {
            let message = refusal(&drives(), json);
            assert!(message.ends_with("name a device: /dev/nvme0n1, /dev/sda"));
        }
    }
}
