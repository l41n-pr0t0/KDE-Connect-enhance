//! JNI entry for the phone app: runs the same core as the desktop (`klink::serve`) on its own
//! thread. The app talks to it over the control socket with the desktop's command and event
//! lines (ADR-044).

use std::path::PathBuf;
use std::sync::{Mutex, Once};

use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::jstring;

static START: Once = Once::new();
static ERROR: Mutex<String> = Mutex::new(String::new());

fn options(config: PathBuf, control: PathBuf, downloads: PathBuf) -> klink::serve::Options {
    let saved_relay = klink::qr::load_relay(&config);
    klink::serve::Options {
        config,
        name: None,
        downloads,
        peers: Vec::new(),
        // The phone's shared storage, for the computer to browse; reading it needs All files access.
        sftp_dirs: ["/storage/emulated/0"].iter().map(PathBuf::from).filter(|p| p.is_dir()).collect(),
        // Making it needs All files access, as synced folders do.
        sync_dir: PathBuf::from("/storage/emulated/0/Knit"),
        mirror: klink::mirror::Options { mode: klink::mirror::Mode::Off, ..Default::default() },
        accept_remote: klink::lan::RemotePolicy::Paired,
        mdns: true,
        bluetooth: false,
        relay: saved_relay.as_ref().map(|r| r.address.clone()),
        relay_group: saved_relay.as_ref().map(|r| r.group.clone()),
        relay_key: saved_relay.and_then(|r| r.key),
        control: Some(control),
    }
}

/// `Core.start(configDir, controlSocket, downloadsDir)`: starts the core once per process.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_l41n_1pr0t0_klink_Core_start<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    config: JString<'l>,
    control: JString<'l>,
    downloads: JString<'l>,
) {
    let mut path = |s: &JString| env.get_string(s).map(|s| PathBuf::from(String::from(s)));
    let (Ok(config), Ok(control), Ok(downloads)) = (path(&config), path(&control), path(&downloads)) else {
        *ERROR.lock().unwrap_or_else(|e| e.into_inner()) = "bad arguments".into();
        return;
    };
    START.call_once(move || {
        std::thread::spawn(move || {
            klink::input::configure("none");
            let result = tokio::runtime::Runtime::new()
                .map_err(|e| e.to_string())
                .and_then(|rt| rt.block_on(klink::serve::serve(options(config, control, downloads), false)));
            if let Err(e) = result {
                *ERROR.lock().unwrap_or_else(|e| e.into_inner()) = e;
            }
        });
    });
}

/// `Core.lastError()`: why the core stopped, or "" while it runs.
#[unsafe(no_mangle)]
pub extern "system" fn Java_io_github_l41n_1pr0t0_klink_Core_lastError<'l>(env: JNIEnv<'l>, _class: JClass<'l>) -> jstring {
    let e = ERROR.lock().unwrap_or_else(|e| e.into_inner()).clone();
    env.new_string(e).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}
