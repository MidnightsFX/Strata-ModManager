//! API keys and tokens: in Windows' Credential Manager, elsewhere in a file only the user can read.

use crate::util::Res;
use std::path::Path;

/// `name` is the Credential Manager entry's user name; `file` the file name used instead off Windows.
pub fn load(data: &Path, name: &str, file: &str) -> Option<String> {
    #[cfg(windows)]
    {
        let _ = (data, file);
        entry(name).ok()?.get_password().ok().filter(|k| !k.is_empty())
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        std::fs::read_to_string(data.join(file)).ok().map(|k| k.trim().to_string()).filter(|k| !k.is_empty())
    }
}

/// Saves the secret, or forgets it with None.
pub fn save(data: &Path, name: &str, file: &str, value: Option<&str>) -> Res<()> {
    #[cfg(windows)]
    {
        let _ = (data, file);
        let e = entry(name)?;
        match value {
            Some(k) => e.set_password(k).map_err(|e| format!("Could not save the key: {e}")),
            None => match e.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(err) => Err(err.to_string()),
            },
        }
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        let path = data.join(file);
        match value {
            Some(k) => {
                crate::util::write_atomic(&path, k.as_bytes())?;
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())
            }
            None => {
                let _ = std::fs::remove_file(path);
                Ok(())
            }
        }
    }
}

#[cfg(windows)]
fn entry(name: &str) -> Res<keyring::Entry> {
    keyring::Entry::new("Strata", name).map_err(|e| e.to_string())
}
