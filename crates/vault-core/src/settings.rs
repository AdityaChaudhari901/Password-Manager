use std::{io::Read, time::Duration};

use serde::{Deserialize, Serialize};

use crate::{ProtectedVaultDirectory, VaultError, storage};

const NAME: &str = "settings.json";
const MAX_BYTES: u64 = 1024;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopTheme {
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DesktopSettings {
    pub theme: DesktopTheme,
    pub idle_minutes: u8,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            theme: DesktopTheme::System,
            idle_minutes: 5,
        }
    }
}

impl DesktopSettings {
    pub(crate) fn timeout(self) -> Result<Duration, VaultError> {
        let duration = Duration::from_secs(u64::from(self.idle_minutes) * 60);
        crate::session::validate_idle(duration)?;
        Ok(duration)
    }
}

pub(crate) fn read(root: &ProtectedVaultDirectory) -> Result<DesktopSettings, VaultError> {
    let file = match root.open_inherited_file(NAME) {
        Ok(file) => file,
        Err(VaultError::Missing) => return Ok(DesktopSettings::default()),
        Err(error) => return Err(error),
    };
    let mut bytes = Vec::new();
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_BYTES
        || bytes
            .iter()
            .copied()
            .find(|byte| !byte.is_ascii_whitespace())
            != Some(b'{')
    {
        return Err(VaultError::InvalidInput);
    }
    let preferences: DesktopSettings =
        serde_json::from_slice(&bytes).map_err(|_| VaultError::InvalidInput)?;
    preferences.timeout()?;
    Ok(preferences)
}

pub(crate) fn write(
    root: &ProtectedVaultDirectory,
    preferences: DesktopSettings,
) -> Result<(), VaultError> {
    preferences.timeout()?;
    let bytes = serde_json::to_vec(&preferences).map_err(|_| VaultError::Storage)?;
    let current = root.open_inherited_file(NAME);
    let replace = match current {
        Ok(file) => {
            drop(file);
            true
        }
        Err(VaultError::Missing) => false,
        Err(error) => return Err(error),
    };
    let stage = storage::staging_directory(root.path())?;
    let staged = stage.path().join(NAME);
    let target = root.path().join(NAME);
    storage::write_new(&staged, &bytes)?;
    if replace {
        storage::replace_file(&staged, &target)
    } else {
        storage::publish_file(&staged, &target)
    }
}
