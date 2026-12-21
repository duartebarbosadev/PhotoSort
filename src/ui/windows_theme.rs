//! Windows: reads the light or dark setting from the registry, where Windows
//! Settings writes it. winit 0.30 asks `ShouldAppsUseDarkMode` instead, which
//! can still give the old answer when the setting changes, so the app switched
//! one change late. winit 0.31 reads the registry too; this file can go once
//! eframe uses it.
use eframe::egui;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::{Arc, Mutex};

type Handle = *mut c_void;
const HKEY_CURRENT_USER: Handle = 0x8000_0001_u32 as i32 as isize as Handle;
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: Handle,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        size: *mut u32,
    ) -> u32;
    fn RegOpenKeyExW(
        key: Handle,
        subkey: *const u16,
        options: u32,
        access: u32,
        opened: *mut Handle,
    ) -> u32;
    fn RegNotifyChangeKeyValue(
        key: Handle,
        subtree: i32,
        filter: u32,
        event: Handle,
        asynchronous: i32,
    ) -> u32;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(
        security: *mut c_void,
        manual_reset: i32,
        signalled: i32,
        name: *const u16,
    ) -> Handle;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

/// What apps are set to. None when Windows has no such setting.
fn setting() -> Option<egui::Theme> {
    const RRF_RT_REG_DWORD: u32 = 0x10;
    let (key, name) = (wide(PERSONALIZE), wide("AppsUseLightTheme"));
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: NUL-terminated names, and an out buffer of the size given.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut value).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(if value == 0 {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    })
}

/// What apps are set to, kept up to date by a thread that sleeps until
/// Windows reports a change and then asks for a new frame. None, also when
/// the thread cannot go on, leaves the theme to winit.
pub(super) fn watch(ctx: &egui::Context) -> Arc<Mutex<Option<egui::Theme>>> {
    let current = Arc::new(Mutex::new(setting()));
    let (shared, ctx) = (current.clone(), ctx.clone());
    let started = std::thread::Builder::new()
        .name("photosort-theme".into())
        .spawn(move || {
            let report = |theme| {
                let before = std::mem::replace(&mut *shared.lock().unwrap(), theme);
                if before != theme {
                    ctx.request_repaint();
                }
            };
            let error = follow(report);
            report(None);
            tracing::warn!(%error, "the Windows light or dark setting is left to winit");
        });
    if let Err(error) = started {
        *current.lock().unwrap() = None;
        tracing::warn!(%error, "the Windows light or dark setting is left to winit");
    }
    current
}

/// Reports the setting now and after every change; returns only on an error.
fn follow(report: impl Fn(Option<egui::Theme>)) -> std::io::Error {
    const KEY_NOTIFY: u32 = 0x10;
    const REG_NOTIFY_CHANGE_LAST_SET: u32 = 4;
    const INFINITE: u32 = u32::MAX;
    let path = wide(PERSONALIZE);
    let mut key = null_mut();
    // SAFETY: a NUL-terminated path and an out parameter for the call. The
    // key and the event below stay open for as long as the app runs.
    let status =
        unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_NOTIFY, &mut key) };
    if status != 0 {
        return std::io::Error::from_raw_os_error(status as i32);
    }
    // SAFETY: no attributes and no name; the event resets itself.
    let changed = unsafe { CreateEventW(null_mut(), 0, 0, null_mut()) };
    if changed.is_null() {
        return std::io::Error::last_os_error();
    }
    loop {
        // Ask for the next change before reading, so none slips in between.
        // SAFETY: the key and event opened above.
        let status =
            unsafe { RegNotifyChangeKeyValue(key, 0, REG_NOTIFY_CHANGE_LAST_SET, changed, 1) };
        if status != 0 {
            return std::io::Error::from_raw_os_error(status as i32);
        }
        report(setting());
        // SAFETY: the event created above.
        if unsafe { WaitForSingleObject(changed, INFINITE) } != 0 {
            return std::io::Error::last_os_error();
        }
    }
}
