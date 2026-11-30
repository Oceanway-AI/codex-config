use super::{transport, Host};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

fn private_directory(home: &Path) -> Result<PathBuf, String> {
    let dir = home.join("media-mcp-grants");
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(_) => return Err("Cannot prepare private media authorization storage.".into()),
    }
    let m = std::fs::symlink_metadata(&dir)
        .map_err(|_| "Cannot inspect media authorization storage.")?;
    if !m.is_dir() {
        return Err("Unsafe media authorization storage.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
            return Err("Media authorization storage is not private.".into());
        }
    }
    Ok(dir)
}

fn path(home: &Path, host: Host, profile: uuid::Uuid) -> Result<PathBuf, String> {
    Ok(private_directory(home)?.join(format!("{}-{}", host.name(), profile)))
}

// Status is a metadata-only operation. In particular, do not use path() here:
// it creates the directory, and load() would unnecessarily decrypt a credential.
pub(super) fn stored(home: &Path, host: Host, profile: uuid::Uuid) -> Result<bool, ()> {
    let dir = home.join("media-mcp-grants");
    let metadata = |p: &Path| match std::fs::symlink_metadata(p) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    };
    let Some(dm) = metadata(&dir)? else {
        return Ok(false);
    };
    if !dm.is_dir() {
        return Err(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if dm.mode() & 0o077 != 0 || dm.uid() != unsafe { libc::geteuid() } {
            return Err(());
        }
    }
    let Some(fm) = metadata(&dir.join(format!("{}-{}", host.name(), profile)))? else {
        return Ok(false);
    };
    if !fm.is_file() || fm.len() == 0 || fm.len() > 8192 {
        return Err(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if fm.mode() & 0o077 != 0 || fm.uid() != unsafe { libc::geteuid() } || fm.nlink() != 1 {
            return Err(());
        }
    }
    Ok(true)
}

pub(super) fn remove(home: &Path, host: Host, profile: uuid::Uuid) -> Result<(), String> {
    std::fs::remove_file(path(home, host, profile)?)
        .map_err(|_| "Could not discard an unused media authorization.".into())
}

pub(super) fn store(
    home: &Path,
    host: Host,
    profile: uuid::Uuid,
    token: &str,
) -> Result<(), String> {
    if !transport::valid_token(token) {
        return Err("Invalid media authorization.".into());
    }
    #[cfg(windows)]
    let bytes = dpapi(token.as_bytes(), true)?;
    #[cfg(not(windows))]
    let bytes = token.as_bytes();
    let path = path(home, host, profile)?;
    crate::config::atomic_write_private(&path, bytes.as_ref())
        .map_err(|_| "Cannot save media authorization.".into())
}

pub(super) fn load(home: &Path, host: Host, profile: uuid::Uuid) -> Result<String, String> {
    let path = path(home, host, profile)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options
        .open(path)
        .map_err(|_| "Connect Oceanway media from API Keys first.")?;
    let m = file
        .metadata()
        .map_err(|_| "Cannot inspect media authorization.")?;
    if !m.is_file() || m.len() > 8192 {
        return Err("Invalid media authorization storage.".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.mode() & 0o077 != 0 || m.uid() != unsafe { libc::geteuid() } {
            return Err("Media authorization is not private.".into());
        }
    }
    let mut bytes = Vec::new();
    file.take(8193)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read media authorization.")?;
    #[cfg(windows)]
    let bytes = dpapi(&bytes, false)?;
    let token = String::from_utf8(bytes).map_err(|_| "Invalid media authorization.")?;
    if !transport::valid_token(&token) {
        return Err("Invalid media authorization.".into());
    }
    Ok(token)
}

// DPAPI without CRYPTPROTECT_LOCAL_MACHINE binds the file to the current Windows user.
#[cfg(windows)]
fn dpapi(bytes: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };
    let input = CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut _,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("Windows could not protect the media authorization.".into());
        }
        let out = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(output.pbData.cast());
        Ok(out)
    }
}
