//! Unlocking this computer with its password (ADR-060): the client side of Knit's lock screen
//! add-on (`desktop/klink-unlock`), and turning that add-on on and off.
//!
//! The add-on runs in LogonUI, as SYSTEM, while the screen is locked, and listens on a named pipe.
//! It gets the password as UTF-8 in one message and answers with Windows' verdict, an NTSTATUS.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY, ERROR_SUCCESS, HANDLE, HLOCAL, LocalFree,
};
use windows::Win32::Security::Authorization::{GetSecurityInfo, SE_KERNEL_OBJECT};
use windows::Win32::Security::{
    IsWellKnownSid, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR, PSID, WinLocalSystemSid,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_NONE, OPEN_EXISTING, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    WriteFile,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::System::RemoteDesktop::{
    ProcessIdToSessionId, WTS_CURRENT_SESSION, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
    WTSSessionInfoEx,
};
use windows::Win32::System::Threading::{GetCurrentProcessId, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    FOLDERID_ProgramFiles, IsUserAnAdmin, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR, w};

/// The add-on's class id.
pub const CLSID: GUID = GUID::from_u128(0x1f0c6a52_8f0e_4d0b_9a57_6d1b7a3c2e94);
const PROVIDER_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Authentication\Credential Providers\{1F0C6A52-8F0E-4D0B-9A57-6D1B7A3C2E94}";
const CLASS_KEY: &str = r"SOFTWARE\Classes\CLSID\{1F0C6A52-8F0E-4D0B-9A57-6D1B7A3C2E94}";
const DLL: &str = "knit_unlock.dll";

/// Longer than any Windows password (256 characters) in UTF-8.
pub const MAX_PASSWORD: usize = 1024;

/// What the user of the locked session may do with the pipe: read and write it, not make another
/// one of the same name (FILE_GENERIC_READ and FILE_GENERIC_WRITE without FILE_APPEND_DATA).
pub const PIPE_ACCESS: u32 = 0x0012_019B;

/// The add-on's pipe in a session.
pub fn pipe_name(session: u32) -> String {
    format!(r"\\.\pipe\knit-unlock-{session}")
}

/// The Windows session this process runs in.
pub fn session() -> Option<u32> {
    let mut id = 0;
    // SAFETY: writes one number to `id`.
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut id) }.ok().map(|()| id)
}

/// Overwrites a password that is no longer needed.
pub fn wipe<T: Copy + Default>(secret: &mut [T]) {
    for c in secret {
        // SAFETY: a valid reference; volatile so that the write is not optimised away.
        unsafe { std::ptr::write_volatile(c, T::default()) };
    }
}

/// Whether the screen is locked; `None` when Windows does not say.
pub fn locked() -> Option<bool> {
    let (mut p, mut len) = (PWSTR::null(), 0);
    // SAFETY: the buffer is Windows' own, read only when large enough and freed once.
    unsafe {
        WTSQuerySessionInformationW(None, WTS_CURRENT_SESSION, WTSSessionInfoEx, &mut p, &mut len).ok()?;
        let info = (len as usize >= size_of::<WTSINFOEXW>()).then(|| p.0.cast::<WTSINFOEXW>().read_unaligned());
        WTSFreeMemory(p.0.cast());
        // WTS_SESSIONSTATE_LOCK is 0, WTS_SESSIONSTATE_UNLOCK is 1.
        match info.filter(|i| i.Level == 1)?.Data.WTSInfoExLevel1.SessionFlags {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Unlocked,
    /// Windows refused the password.
    Wrong,
    /// Windows locked the account after too many wrong passwords.
    LockedOut,
    /// The screen is not locked.
    NotLocked,
    /// The add-on is not on, or the lock screen did not load it.
    NoAddOn,
    /// Anything else; the NTSTATUS, or 0.
    Failed(i32),
}

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: this type owns its handle.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// Whether SYSTEM made this pipe. Any program could make one of this name before the lock screen
/// does, to be given the password; only SYSTEM can make SYSTEM its owner.
fn made_by_system(pipe: &Handle) -> bool {
    let (mut owner, mut sd) = (PSID::default(), PSECURITY_DESCRIPTOR::default());
    // SAFETY: `owner` points into `sd`, which is freed after its last use.
    unsafe {
        let ok = GetSecurityInfo(
            pipe.0,
            SE_KERNEL_OBJECT,
            OWNER_SECURITY_INFORMATION,
            Some(&mut owner),
            None,
            None,
            None,
            Some(&mut sd),
        ) == ERROR_SUCCESS;
        let system = ok && IsWellKnownSid(owner, WinLocalSystemSid).as_bool();
        let _ = LocalFree(Some(HLOCAL(sd.0)));
        system
    }
}

fn open_pipe() -> Option<Handle> {
    let name = HSTRING::from(pipe_name(session()?));
    let until = Instant::now() + Duration::from_secs(5);
    loop {
        // SAFETY: `name` outlives the call. The flags keep the other side from acting as this user.
        let pipe = unsafe {
            CreateFileW(
                &name,
                PIPE_ACCESS,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
                None,
            )
        };
        match pipe {
            Ok(h) => return Some(Handle(h)).filter(made_by_system),
            // The lock screen is still coming up.
            Err(e)
                if Instant::now() < until
                    && [ERROR_FILE_NOT_FOUND.to_hresult(), ERROR_PIPE_BUSY.to_hresult()].contains(&e.code()) =>
            {
                std::thread::sleep(Duration::from_millis(200));
            }
            Err(_) => return None,
        }
    }
}

/// What Windows' answer to a password means.
fn verdict(status: i32) -> Outcome {
    match status.cast_unsigned() {
        // STATUS_LOGON_FAILURE, STATUS_WRONG_PASSWORD
        0xC000_006D | 0xC000_006A => Outcome::Wrong,
        // STATUS_ACCOUNT_LOCKED_OUT
        0xC000_0234 => Outcome::LockedOut,
        _ => Outcome::Failed(status),
    }
}

/// Hands the password to the lock screen and waits for what comes of it. The password is wiped.
pub fn unlock(password: String) -> Outcome {
    let mut password = password.into_bytes();
    let outcome = hand_over(&password);
    wipe(&mut password);
    outcome
}

fn hand_over(password: &[u8]) -> Outcome {
    if password.is_empty() || password.len() > MAX_PASSWORD {
        return Outcome::Wrong;
    }
    if locked() == Some(false) {
        return Outcome::NotLocked;
    }
    if !on() {
        return Outcome::NoAddOn;
    }
    let Some(pipe) = open_pipe() else { return Outcome::NoAddOn };
    let (mut written, mut read, mut answer) = (0, 0, [0u8; 4]);
    // SAFETY: the buffers outlive the calls, which are not overlapped.
    let answered = unsafe {
        if WriteFile(pipe.0, Some(password), Some(&mut written), None).is_err() {
            return Outcome::Failed(0);
        }
        ReadFile(pipe.0, Some(&mut answer), Some(&mut read), None).is_ok() && read == 4
    };
    let status = i32::from_le_bytes(answer);
    if answered && status < 0 {
        return verdict(status);
    }
    // The right password: the lock screen goes, and the add-on with it, often before it answers.
    let until = Instant::now() + Duration::from_secs(8);
    while Instant::now() < until {
        if locked() == Some(false) {
            return Outcome::Unlocked;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Outcome::Failed(status)
}

/// Whether the add-on is on.
pub fn on() -> bool {
    let read = |key: &str| {
        let key = HSTRING::from(key);
        // SAFETY: `key` outlives the call; only whether the value exists is asked.
        let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, &key, PCWSTR::null(), RRF_RT_REG_SZ, None, None, None) };
        r == ERROR_SUCCESS
    };
    read(PROVIDER_KEY) && read(&format!(r"{CLASS_KEY}\InprocServer32"))
}

fn set_value(key: &str, name: PCWSTR, value: &str) -> Result<(), String> {
    let (key, mut h) = (HSTRING::from(key), HKEY::default());
    let data: Vec<u8> = value.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    // SAFETY: the strings outlive the calls; the key is closed once.
    let result = unsafe {
        let made =
            RegCreateKeyExW(HKEY_LOCAL_MACHINE, &key, None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut h, None);
        if made != ERROR_SUCCESS {
            made
        } else {
            let set = RegSetValueExW(h, name, None, REG_SZ, Some(&data));
            let _ = RegCloseKey(h);
            set
        }
    };
    result.ok().map_err(|e| format!("registry: {}", e.message()))
}

/// Where the add-on is kept: a folder only administrators can change, as the lock screen runs it
/// as SYSTEM.
fn home() -> Result<PathBuf, String> {
    crate::known_folder(&FOLDERID_ProgramFiles).map(|p| p.join("Knit")).ok_or_else(|| "no Program Files folder".into())
}

/// Puts the add-on in place and tells Windows about it. As an administrator.
fn turn_on(from: &Path) -> Result<(), String> {
    let home = home()?;
    std::fs::create_dir_all(&home).map_err(|e| format!("{}: {e}", home.display()))?;
    let dll = home.join(DLL);
    std::fs::copy(from.join(DLL), &dll).map_err(|e| format!("{}: {e}", dll.display()))?;
    set_value(CLASS_KEY, PCWSTR::null(), "Knit Unlock")?;
    let server = format!(r"{CLASS_KEY}\InprocServer32");
    set_value(&server, PCWSTR::null(), &dll.to_string_lossy())?;
    set_value(&server, w!("ThreadingModel"), "Apartment")?;
    // Last: from here on the lock screen loads it.
    set_value(PROVIDER_KEY, PCWSTR::null(), "Knit Unlock")
}

/// Undoes [turn_on].
fn turn_off() -> Result<(), String> {
    for key in [PROVIDER_KEY, CLASS_KEY] {
        let key = HSTRING::from(key);
        // SAFETY: `key` outlives the call.
        let r = unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, &key) };
        if r != ERROR_SUCCESS && r != ERROR_FILE_NOT_FOUND {
            return Err(format!("registry: {}", r.to_hresult().message()));
        }
    }
    let home = home()?;
    match std::fs::remove_file(home.join(DLL)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{DLL}: {e}")),
        _ => {}
    }
    // Only when nothing else is in it.
    let _ = std::fs::remove_dir(home);
    Ok(())
}

/// Turns the add-on on or off, asking for administrator rights when this process has none: this
/// program then runs again with `args`, which must lead back here.
pub fn set(on: bool, args: &str) -> Result<(), String> {
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    // SAFETY: no arguments.
    if unsafe { IsUserAnAdmin() }.as_bool() {
        return if on { turn_on(me.parent().unwrap_or(Path::new("."))) } else { turn_off() };
    }
    let (file, args) = (HSTRING::from(me.as_os_str()), HSTRING::from(args));
    let mut run = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call; the process handle is closed once, after the wait.
    unsafe {
        ShellExecuteExW(&mut run).map_err(|_| "Windows was not given permission".to_string())?;
        let process = Handle(run.hProcess);
        WaitForSingleObject(process.0, INFINITE);
    }
    if self::on() == on { Ok(()) } else { Err("Windows did not take the change".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_keys_name_the_class() {
        let id = format!("{{{CLSID:?}}}");
        assert!(PROVIDER_KEY.ends_with(&id) && CLASS_KEY.ends_with(&id), "{id}");
    }

    #[test]
    fn windows_answers() {
        assert_eq!(verdict(0xC000_006D_u32.cast_signed()), Outcome::Wrong);
        assert_eq!(verdict(0xC000_0234_u32.cast_signed()), Outcome::LockedOut);
        assert_eq!(verdict(-1), Outcome::Failed(-1));
    }

    #[test]
    fn a_wiped_password_is_gone() {
        let mut p = *b"secret";
        wipe(&mut p);
        assert_eq!(p, [0; 6]);
    }
}
