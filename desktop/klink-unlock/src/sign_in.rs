//! Who is locked out, and their password packed for Windows, as Microsoft's credential provider
//! sample does it (`CSampleCredential::GetSerialization`, `helpers.cpp`).

use klink_win::unlock::{CLSID, wipe};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, E_OUTOFMEMORY, HANDLE, HLOCAL, LocalFree};
use windows::Win32::Security::Authentication::Identity::{
    KERB_INTERACTIVE_LOGON, KERB_INTERACTIVE_UNLOCK_LOGON, KERB_LOGON_SUBMIT_TYPE, KerbInteractiveLogon,
    KerbWorkstationUnlockLogon, LSA_STRING, LSA_UNICODE_STRING, LsaConnectUntrusted, LsaDeregisterLogonProcess,
    LsaLookupAuthenticationPackage,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::Credentials::{
    CRED_PACK_FLAGS, CRED_PACK_ID_PROVIDER_CREDENTIALS, CRED_PACK_PROTECTED_CREDENTIALS, CredPackAuthenticationBufferW,
    CredProtectW,
};
use windows::Win32::Security::{LookupAccountNameW, PSID, SID_NAME_USE};
use windows::Win32::Storage::EnhancedStorage::PKEY_Identity_QualifiedUserName;
use windows::Win32::System::Com::{CoTaskMemAlloc, CoTaskMemFree};
use windows::Win32::System::RemoteDesktop::{
    WTS_INFO_CLASS, WTSDomainName, WTSFreeMemory, WTSQuerySessionInformationW, WTSUserName,
};
use windows::Win32::UI::Shell::{
    CPUS_UNLOCK_WORKSTATION, CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION, CREDENTIAL_PROVIDER_USAGE_SCENARIO,
    ICredentialProviderUserArray,
};
use windows::core::{Error, HSTRING, PCWSTR, PSTR, PWSTR, Result};

/// A password as UTF-16, wiped when dropped.
pub struct Secret(Vec<u16>);

impl Secret {
    pub fn new(utf8: &[u8]) -> Option<Secret> {
        let text = std::str::from_utf8(utf8).ok()?;
        // Its size is known first, so that growing leaves no copies behind.
        let mut units = Vec::with_capacity(utf8.len().saturating_add(1));
        units.extend(text.encode_utf16());
        let secret = Secret(units);
        (!secret.0.is_empty() && !secret.0.contains(&0)).then_some(secret)
    }

    /// With the zero at its end that Windows' calls want.
    fn terminated(&self) -> Secret {
        let mut units = Vec::with_capacity(self.0.len().saturating_add(1));
        units.extend_from_slice(&self.0);
        units.push(0);
        Secret(units)
    }

    /// Encrypted for this sign-in (CredProtect), so it is not in the clear on its way to LSA.
    fn protected(&self) -> Result<Secret> {
        let clear = self.terminated();
        let mut len = 0;
        // SAFETY: the first call only asks for the size; the second writes at most `len` units.
        unsafe {
            let _ = CredProtectW(false, &clear.0, PWSTR::null(), &mut len, None);
            if len == 0 {
                return Err(Error::from_thread());
            }
            let mut out = Secret(vec![0; len as usize]);
            CredProtectW(false, &clear.0, PWSTR(out.0.as_mut_ptr()), &mut len, None)?;
            let end = out.0.iter().position(|c| *c == 0).unwrap_or(out.0.len());
            out.0.truncate(end);
            Ok(out)
        }
    }
}

impl Drop for Secret {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}

/// The user of the locked session.
pub struct User {
    pub sid: String,
    domain: String,
    name: String,
    /// `MicrosoftAccount\…` or `AzureAD\…`: an account that is not checked by this PC or a domain.
    online: Option<String>,
}

impl User {
    /// `None` when nobody is signed in to the session. `users` are the lock screen's.
    pub fn of_session(session: u32, users: Option<&ICredentialProviderUserArray>) -> Option<User> {
        let name = session_text(session, WTSUserName).filter(|n| !n.is_empty())?;
        let domain = session_text(session, WTSDomainName)?;
        let sid = sid_of(&format!(r"{domain}\{name}"))?;
        let online = users.and_then(|u| qualified_name(u, &sid)).filter(|q| is_online(q));
        Some(User { sid, domain, name, online })
    }
}

fn is_online(qualified: &str) -> bool {
    let domain = qualified.split_once('\\').map_or("", |(d, _)| d);
    ["MicrosoftAccount", "AzureAD"].iter().any(|d| d.eq_ignore_ascii_case(domain))
}

fn session_text(session: u32, what: WTS_INFO_CLASS) -> Option<String> {
    let (mut p, mut len) = (PWSTR::null(), 0);
    // SAFETY: Windows' own zero-terminated string, copied and freed once.
    unsafe {
        WTSQuerySessionInformationW(None, session, what, &mut p, &mut len).ok()?;
        let s = p.to_string().ok();
        WTSFreeMemory(p.0.cast());
        s
    }
}

fn sid_of(account: &str) -> Option<String> {
    let account = HSTRING::from(account);
    let (mut sid, mut sid_len) = ([0u64; 9], 72); // SECURITY_MAX_SID_SIZE is 68, aligned for a SID
    let (mut domain, mut domain_len) = ([0u16; 256], 256);
    let (mut kind, mut text) = (SID_NAME_USE::default(), PWSTR::null());
    // SAFETY: the buffers are as large as said; the string is copied and freed once.
    unsafe {
        let psid = PSID(sid.as_mut_ptr().cast());
        LookupAccountNameW(
            PCWSTR::null(),
            &account,
            Some(psid),
            &mut sid_len,
            Some(PWSTR(domain.as_mut_ptr())),
            &mut domain_len,
            &mut kind,
        )
        .ok()?;
        ConvertSidToStringSidW(psid, &mut text).ok()?;
        let s = text.to_string().ok();
        let _ = LocalFree(Some(HLOCAL(text.0.cast())));
        s
    }
}

/// The lock screen's full name (`MicrosoftAccount\me@example.com`) of the user with this SID.
fn qualified_name(users: &ICredentialProviderUserArray, sid: &str) -> Option<String> {
    let take = |p: PWSTR| {
        // SAFETY: a zero-terminated string made for us, copied and freed once.
        unsafe {
            let s = p.to_string().ok();
            CoTaskMemFree(Some(p.0.cast()));
            s
        }
    };
    // SAFETY: calls on live COM objects.
    unsafe {
        (0..users.GetCount().ok()?)
            .filter_map(|i| users.GetAt(i).ok())
            .find(|u| u.GetSid().ok().and_then(take).as_deref() == Some(sid))
            .and_then(|u| u.GetStringValue(&PKEY_Identity_QualifiedUserName).ok())
            .and_then(take)
    }
}

/// A string in memory that LogonUI frees.
pub fn co_string(s: &str) -> Result<PWSTR> {
    let units: Vec<u16> = s.encode_utf16().chain([0]).collect();
    // SAFETY: a new block of exactly this many units.
    unsafe {
        let p = CoTaskMemAlloc(size_of_val(units.as_slice())).cast::<u16>();
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        p.copy_from_nonoverlapping(units.as_ptr(), units.len());
        Ok(PWSTR(p))
    }
}

/// The Negotiate package's number in LSA.
fn negotiate() -> Result<u32> {
    let (mut lsa, mut package) = (HANDLE::default(), 0);
    let mut name = *b"Negotiate";
    let len = name.len() as u16;
    let name = LSA_STRING { Length: len, MaximumLength: len, Buffer: PSTR(name.as_mut_ptr()) };
    // SAFETY: `name` outlives the calls; the connection is closed once.
    unsafe {
        LsaConnectUntrusted(&mut lsa).ok()?;
        let found = LsaLookupAuthenticationPackage(lsa, &name, &mut package).ok();
        let _ = LsaDeregisterLogonProcess(lsa);
        found.map(|()| package)
    }
}

pub fn pack(
    user: &User,
    secret: &Secret,
    scenario: CREDENTIAL_PROVIDER_USAGE_SCENARIO,
) -> Result<CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION> {
    let package = negotiate()?;
    let (block, size) = match &user.online {
        Some(account) => pack_online(account, secret)?,
        None => {
            let kind =
                if scenario == CPUS_UNLOCK_WORKSTATION { KerbWorkstationUnlockLogon } else { KerbInteractiveLogon };
            pack_local(&user.domain, &user.name, &secret.protected()?, kind)?
        }
    };
    Ok(CREDENTIAL_PROVIDER_CREDENTIAL_SERIALIZATION {
        ulAuthenticationPackage: package,
        clsidCredentialProvider: CLSID,
        cbSerialization: size,
        rgbSerialization: block,
    })
}

/// Microsoft and Entra accounts.
fn pack_online(account: &str, secret: &Secret) -> Result<(*mut u8, u32)> {
    let (account, password) = (HSTRING::from(account), secret.terminated());
    let flags = CRED_PACK_FLAGS(CRED_PACK_PROTECTED_CREDENTIALS.0 | CRED_PACK_ID_PROVIDER_CREDENTIALS.0);
    let mut size = 0;
    // SAFETY: the first call only asks for the size; the second writes at most that much into a new
    // block, which LogonUI frees.
    unsafe {
        let password = PCWSTR(password.0.as_ptr());
        let _ = CredPackAuthenticationBufferW(flags, &account, password, None, &mut size);
        if size == 0 {
            return Err(Error::from_thread());
        }
        let p = CoTaskMemAlloc(size as usize).cast::<u8>();
        if p.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        if let Err(e) = CredPackAuthenticationBufferW(flags, &account, password, Some(p), &mut size) {
            CoTaskMemFree(Some(p.cast()));
            return Err(e);
        }
        Ok((p, size))
    }
}

/// Accounts of this PC or of a domain: a KERB_INTERACTIVE_UNLOCK_LOGON with its strings behind it
/// and their offsets for pointers.
fn pack_local(domain: &str, name: &str, password: &Secret, kind: KERB_LOGON_SUBMIT_TYPE) -> Result<(*mut u8, u32)> {
    let domain: Vec<u16> = domain.encode_utf16().collect();
    let name: Vec<u16> = name.encode_utf16().collect();
    let head = size_of::<KERB_INTERACTIVE_UNLOCK_LOGON>();
    let mut at = head;
    let mut place = |s: &[u16]| {
        let bytes = u16::try_from(size_of_val(s)).ok()?;
        let u = LSA_UNICODE_STRING {
            Length: bytes,
            MaximumLength: bytes,
            Buffer: PWSTR(std::ptr::without_provenance_mut(at)),
        };
        at = at.saturating_add(bytes.into());
        Some(u)
    };
    let (Some(d), Some(n), Some(p)) = (place(&domain), place(&name), place(&password.0)) else {
        return Err(E_INVALIDARG.into());
    };
    let logon = KERB_INTERACTIVE_UNLOCK_LOGON {
        Logon: KERB_INTERACTIVE_LOGON { MessageType: kind, LogonDomainName: d, UserName: n, Password: p },
        // Winlogon fills it in.
        LogonId: Default::default(),
    };
    let size = u32::try_from(at).map_err(|_| Error::from(E_FAIL))?;
    // SAFETY: a new block of `at` bytes: the struct, then the three strings end to end. LogonUI
    // frees it.
    unsafe {
        let block = CoTaskMemAlloc(at).cast::<u8>();
        if block.is_null() {
            return Err(E_OUTOFMEMORY.into());
        }
        std::ptr::write_bytes(block, 0, head);
        block.cast::<KERB_INTERACTIVE_UNLOCK_LOGON>().write(logon);
        let mut to = block.add(head).cast::<u16>();
        for s in [&domain, &name, &password.0] {
            to.copy_from_nonoverlapping(s.as_ptr(), s.len());
            to = to.add(s.len());
        }
        Ok((block, size))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn strings_follow_the_struct_and_are_found_by_offset() {
        let secret = Secret::new("pä$s".as_bytes()).unwrap();
        let (p, size) = pack_local("PC", "me", &secret, KerbWorkstationUnlockLogon).unwrap();
        // SAFETY: the block just made, read within its size and freed once.
        unsafe {
            let k = p.cast::<KERB_INTERACTIVE_UNLOCK_LOGON>().read();
            let read = |u: LSA_UNICODE_STRING| {
                let units = std::slice::from_raw_parts(p.add(u.Buffer.0 as usize).cast::<u16>(), u.Length as usize / 2);
                String::from_utf16(units).unwrap()
            };
            assert_eq!(k.Logon.MessageType, KerbWorkstationUnlockLogon);
            assert_eq!(read(k.Logon.LogonDomainName), "PC");
            assert_eq!(read(k.Logon.UserName), "me");
            assert_eq!(read(k.Logon.Password), "pä$s");
            assert_eq!(size as usize, size_of::<KERB_INTERACTIVE_UNLOCK_LOGON>() + 2 * (2 + 2 + 4));
            CoTaskMemFree(Some(p.cast()));
        }
    }

    #[test]
    fn no_password_no_secret() {
        assert!(Secret::new(b"").is_none());
        assert!(Secret::new(b"a\0b").is_none());
        assert!(Secret::new(&[0xff, 0xfe]).is_none());
    }

    #[test]
    fn online_accounts_are_told_by_their_domain() {
        assert!(is_online(r"MicrosoftAccount\me@example.com") && is_online(r"AzureAD\MeExample"));
        assert!(!is_online(r"DESKTOP\me") && !is_online("me"));
    }
}
