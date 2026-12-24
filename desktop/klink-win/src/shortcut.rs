//! The Start menu entry. Windows shows a program's notifications in the corner of the screen only
//! when a Start menu shortcut carries the program's id; otherwise they go to the list unseen.

use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantToStringAlloc};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, IPersistFile, STGM_READWRITE,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{IShellLinkW, SHStrDupW, ShellLink};
use windows::core::{GUID, HSTRING, Interface, PCWSTR, Result};

/// PKEY_AppUserModel_ID.
const APP_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
    pid: 5,
};

/// Makes sure the shortcut [link] exists and carries [id]. One that still leads to a program keeps
/// its target (an installed Knit, while another copy runs); else it leads to [exe].
pub fn ensure(link: &Path, exe: &Path, id: &str) -> std::result::Result<(), String> {
    let (link, exe, id) = (link.to_owned(), exe.to_owned(), id.to_owned());
    // The shell's objects want a thread of their own kind.
    std::thread::spawn(move || {
        // SAFETY: balanced by the end of this thread, which owns every object made on it.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        if target(&link)?.is_some_and(|(to, has)| to.is_file() && has == id) {
            Ok(())
        } else {
            write(&link, &exe, &id)
        }
    })
    .join()
    .map_err(|_| "the thread failed".to_string())?
    .map_err(|e| format!("{e}"))
}

fn open(link: &Path) -> Result<IShellLinkW> {
    // SAFETY: a standard system class; the path is zero-terminated and lives through the call.
    unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        if link.is_file() {
            shell
                .cast::<IPersistFile>()?
                .Load(&HSTRING::from(link.as_os_str()), STGM_READWRITE)?;
        }
        Ok(shell)
    }
}

fn target_of(shell: &IShellLinkW) -> Result<PathBuf> {
    let mut buf = [0u16; 1024];
    // SAFETY: the buffer lives through the call, which gets its length.
    unsafe { shell.GetPath(&mut buf, std::ptr::null_mut(), 0)? };
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Ok(std::ffi::OsString::from_wide(&buf[..len]).into())
}

/// Where [link] leads and the id it carries; `None` without a link.
fn target(link: &Path) -> Result<Option<(PathBuf, String)>> {
    if !link.is_file() {
        return Ok(None);
    }
    let shell = open(link)?;
    // SAFETY: the string is ours to free, once, after it is copied.
    let id = unsafe {
        let value = shell.cast::<IPropertyStore>()?.GetValue(&APP_ID);
        value
            .and_then(|v| PropVariantToStringAlloc(&v))
            .map_or_else(
                |_| String::new(),
                |p| {
                    let s = p.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(p.0 as *const _));
                    s
                },
            )
    };
    Ok(Some((target_of(&shell)?, id)))
}

fn write(link: &Path, exe: &Path, id: &str) -> Result<()> {
    let shell = open(link)?;
    let wide: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the strings live through the calls; the variant gets its own copy of the id, which
    // its drop frees.
    unsafe {
        if !target_of(&shell).is_ok_and(|to| to.is_file()) {
            shell.SetPath(PCWSTR(wide.as_ptr()))?;
        }
        let mut value = PROPVARIANT::default();
        let inner = &mut *value.Anonymous.Anonymous;
        inner.Anonymous.pwszVal = SHStrDupW(&HSTRING::from(id))?;
        inner.vt = VT_LPWSTR;
        let store: IPropertyStore = shell.cast()?;
        store.SetValue(&APP_ID, &value)?;
        store.Commit()?;
        shell
            .cast::<IPersistFile>()?
            .Save(&HSTRING::from(link.as_os_str()), true)
    }
}

/// The user's Start menu folder.
pub fn programs() -> Option<PathBuf> {
    crate::known_folder(&windows::Win32::UI::Shell::FOLDERID_Programs)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_gets_the_id_and_keeps_a_good_target() {
        let dir = std::env::temp_dir().join(format!("knit-link-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (link, one, two) = (
            dir.join("Knit.lnk"),
            dir.join("one.exe"),
            dir.join("two.exe"),
        );
        std::fs::write(&one, "").unwrap();
        std::fs::write(&two, "").unwrap();
        let read = |link: &Path, want: &'static str| {
            let link = link.to_owned();
            std::thread::spawn(move || {
                // SAFETY: as in ensure().
                unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
                let (to, id) = target(&link).unwrap().unwrap();
                // Wine cannot read the id back.
                assert!(
                    id.is_empty() && std::env::var_os("WINEPREFIX").is_some() || id == want,
                    "{id}"
                );
                to.file_name().unwrap().to_owned()
            })
            .join()
            .unwrap()
        };
        ensure(&link, &one, "a.b").unwrap();
        assert_eq!(read(&link, "a.b"), "one.exe");
        ensure(&link, &two, "c.d").unwrap();
        assert_eq!(read(&link, "c.d"), "one.exe");
        std::fs::remove_file(&one).unwrap();
        ensure(&link, &two, "c.d").unwrap();
        assert_eq!(read(&link, "c.d"), "two.exe");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
