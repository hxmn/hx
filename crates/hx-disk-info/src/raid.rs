//! The drives behind a RAID controller, which the system does not see.

use serde::{Deserialize, Serialize};

use crate::model::{Drive, RaidRole};
use crate::smart::{Address, SmartError, scan_addresses};

/// A drive behind a RAID controller.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhysicalDrive {
    /// The number of the controller.
    pub controller: u32,
    /// The number of the drive at the controller.
    pub number: u32,
}

/// Why the drives behind a controller are not known.
#[derive(Debug, thiserror::Error)]
pub enum RaidError {
    /// `smartctl` could not look for them.
    #[error(transparent)]
    Smart(#[from] SmartError),
    /// It found none.
    #[error("smartctl found no drive behind the controller")]
    Empty,
}

impl PhysicalDrive {
    /// Its id, such as `megaraid0-8`.
    #[must_use]
    pub fn id(&self) -> String {
        format!("megaraid{}-{}", self.controller, self.number)
    }

    /// How `smartctl` reaches it.
    #[must_use]
    pub fn address(&self) -> Address {
        Address {
            path: format!("/dev/bus/{}", self.controller).into(),
            protocol: Some(format!("megaraid,{}", self.number)),
        }
    }

    /// What is known about it before it is asked.
    #[must_use]
    pub fn to_drive(&self) -> Drive {
        Drive {
            id: self.id(),
            path: self.address().path,
            raid: Some(RaidRole::Physical(self.controller)),
            ..Drive::default()
        }
    }

    fn from_address(address: &Address) -> Option<Self> {
        let controller = address.path.to_str()?.strip_prefix("/dev/bus/")?;
        let number = address.protocol.as_deref()?.strip_prefix("megaraid,")?;
        Some(Self {
            controller: controller.parse().ok()?,
            number: number.parse().ok()?,
        })
    }
}

/// The drives behind a `controller`, also those of its other arrays.
///
/// # Errors
///
/// Fails when `smartctl` is missing or does not find any.
pub fn read_physical(controller: u32) -> Result<Vec<PhysicalDrive>, RaidError> {
    let drives = physical_drives(&scan_addresses()?, controller);
    if drives.is_empty() {
        return Err(RaidError::Empty);
    }
    Ok(drives)
}

fn physical_drives(addresses: &[Address], controller: u32) -> Vec<PhysicalDrive> {
    let drives = addresses.iter().filter_map(PhysicalDrive::from_address);
    let mut drives: Vec<PhysicalDrive> = drives
        .filter(|drive| drive.controller == controller)
        .collect();
    drives.sort_by_key(|drive| drive.number);
    drives
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_drives_of_the_controller_are_taken() {
        let address = |path: &str, protocol: &str| Address {
            path: path.into(),
            protocol: Some(protocol.into()),
        };
        let addresses = [
            address("/dev/sda", "scsi"),
            address("/dev/bus/0", "megaraid,10"),
            address("/dev/bus/0", "megaraid,8"),
            address("/dev/bus/1", "megaraid,8"),
            address("/dev/bus/0", "sssraid,0,1"),
        ];
        let drives = physical_drives(&addresses, 0);
        let ids: Vec<String> = drives.iter().map(PhysicalDrive::id).collect();
        assert_eq!(ids, ["megaraid0-8", "megaraid0-10"]);
        assert_eq!(drives[0].address(), addresses[2]);
        assert_eq!(physical_drives(&addresses, 2), []);
    }
}
