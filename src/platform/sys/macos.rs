#![allow(unexpected_cfgs)]

use slint::winit_030::WinitWindowAccessor;
use std::io::Read;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

const APP_ID: &str = "yamusic-rs";
const BUNDLE_ID: &str = "ru.yamusic.rs";

#[allow(dead_code)]
pub fn audio_identity() {}

pub fn created(w: &slint::Window) -> bool {
    w.with_winit_window(|_| ()).is_some()
}

pub fn prepare(w: &slint::Window) {
    use slint::winit_030::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let view = w
        .with_winit_window(|win| {
            win.window_handle().ok().and_then(|h| match h.as_raw() {
                RawWindowHandle::AppKit(a) => Some(a.ns_view.as_ptr() as usize),
                _ => None,
            })
        })
        .flatten();
    let Some(view) = view else { return };
    dispatch::Queue::main().exec_async(move || unsafe {
        use objc::runtime::Object;
        use objc::{msg_send, sel, sel_impl};
        let view = view as *mut Object;
        let window: *mut Object = msg_send![view, window];
        if window.is_null() {
            return;
        }
        let _: () = msg_send![window, setTitlebarAppearsTransparent: true];
        let mask: u64 = msg_send![window, styleMask];
        let _: () = msg_send![window, setStyleMask: mask | (1u64 << 15)];
        let _: () = msg_send![window, setTitleVisibility: 1i64];
    });
}

pub fn minimize(w: &slint::Window) {
    w.set_minimized(true);
}

pub fn raise(w: &slint::Window) {
    w.set_minimized(false);
    w.with_winit_window(|w| w.focus_window());
}

pub fn scale(w: &slint::Window) -> f32 {
    w.with_winit_window(|w| w.scale_factor() as f32).unwrap_or(1.0)
}

pub fn wheel_px(_horizontal: bool) -> Option<f32> {
    None
}

pub fn work_area(w: &slint::Window) -> (i32, i32, i32, i32) {
    w.with_winit_window(|w| {
        let m = w.current_monitor()?;
        let (p, s) = (m.position(), m.size());
        Some((p.x, p.y, p.x + s.width as i32, p.y + s.height as i32))
    })
    .flatten()
    .unwrap_or_else(|| {
        let s = w.size();
        (0, 0, s.width as i32, s.height as i32)
    })
}

fn as_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn osascript(script: &str) -> Option<String> {
    let out = Command::new("osascript").arg("-e").arg(script).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

pub fn pick_image(_: &slint::Window, title: &str) -> Option<String> {
    let script = format!(
        "set f to choose file with prompt \"{}\" of type {{\"public.image\"}}\nPOSIX path of f",
        as_escape(title)
    );
    osascript(&script).filter(|p| !p.is_empty())
}

pub fn pick_audio(_: &slint::Window, title: &str) -> Vec<String> {
    let script = format!(
        "set fs to choose file with prompt \"{}\" of type {{\"public.audio\"}} with multiple selections allowed\n\
         set out to \"\"\n\
         repeat with f in fs\n\
         set out to out & (POSIX path of f) & linefeed\n\
         end repeat\n\
         return out",
        as_escape(title)
    );
    osascript(&script)
        .map(|list| list.lines().filter(|l| !l.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

pub fn pick_folder(_: &slint::Window, title: &str, start: &str) -> Option<String> {
    let script = format!(
        "set d to choose folder with prompt \"{}\" default location POSIX file \"{}\"\nPOSIX path of d",
        as_escape(title),
        as_escape(start)
    );
    osascript(&script).filter(|p| !p.is_empty())
}

pub fn open_url(url: &str) {
    if let Ok(mut child) = Command::new("open").arg(url).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

pub fn reveal_file(path: &str) {
    if let Ok(mut child) = Command::new("open").arg("-R").arg(path).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

pub fn trim_memory() {
    unsafe {
        extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
        }
        malloc_zone_pressure_relief(std::ptr::null_mut(), 0);
    }
}

pub fn release_memory() {
    trim_memory();
}

pub fn system_light_theme() -> bool {
    let out = Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).stderr(Stdio::null()).output();
    !matches!(out, Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "Dark")
}

pub fn preferred_languages() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(o) = Command::new("defaults").args(["read", "-g", "AppleLanguages"]).stderr(Stdio::null()).output() {
        if o.status.success() {
            out.extend(
                String::from_utf8_lossy(&o.stdout)
                    .split(['"', ','])
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && *s != "(" && *s != ")")
                    .map(String::from),
            );
        }
    }
    out
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()))
}

pub fn config_base() -> PathBuf {
    home().join("Library").join("Application Support")
}

pub fn cache_base() -> PathBuf {
    home().join("Library").join("Caches")
}

pub fn music_dir() -> PathBuf {
    home().join("Music")
}

pub fn hostname() -> Option<String> {
    let out = Command::new("hostname").stderr(Stdio::null()).output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!name.is_empty()).then_some(name)
}

thread_local! {
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = const { std::cell::RefCell::new(None) };
}

pub fn copy_text(text: &str) {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        if let Some(c) = c.as_mut() {
            let _ = c.set_text(text);
        }
    });
}

pub fn copy_image(width: u32, height: u32, rgba: &[u8]) {
    CLIPBOARD.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = arboard::Clipboard::new().ok();
        }
        if let Some(c) = c.as_mut() {
            let image = arboard::ImageData { width: width as usize, height: height as usize, bytes: rgba.into() };
            let _ = c.set_image(image);
        }
    });
}

fn autostart_file() -> PathBuf {
    home().join("Library").join("LaunchAgents").join(format!("{BUNDLE_ID}.plist"))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

pub fn set_autostart(on: bool) -> bool {
    let file = autostart_file();
    if !on {
        return std::fs::remove_file(&file).is_ok() || !file.exists();
    }
    let Some(exe) = std::env::current_exe().ok() else { return false };
    let entry = format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{BUNDLE_ID}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
</dict>
</plist>
"#,
        xml_escape(&exe.to_string_lossy())
    );
    file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&file, entry).is_ok()
}

pub fn refresh_autostart() {
    if autostart_enabled() {
        set_autostart(true);
    }
}

fn socket_path() -> PathBuf {
    let uid = unsafe { libc_getuid() };
    std::env::temp_dir().join(format!("{APP_ID}-{uid}.sock"))
}

extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

pub fn claim_instance() -> bool {
    let path = socket_path();
    let listener = match UnixListener::bind(&path) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            if UnixStream::connect(&path).is_ok() {
                return false;
            }
            let _ = std::fs::remove_file(&path);
            match UnixListener::bind(&path) {
                Ok(l) => l,
                Err(_) => return true,
            }
        }
        Err(_) => return true,
    };
    *LISTENER.lock().unwrap() = Some(listener);
    true
}

pub fn wake_existing() {
    use std::io::Write;
    if let Ok(mut s) = UnixStream::connect(socket_path()) {
        let _ = s.write_all(b"show");
    }
}

pub fn on_wake(f: impl Fn() + Send + 'static) {
    let Some(listener) = LISTENER.lock().unwrap().take() else { return };
    std::thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let mut buf = [0u8; 4];
            if s.read(&mut buf).is_ok_and(|n| n > 0) {
                f();
            }
        }
    });
}

pub fn cleanup() {
    let _ = std::fs::remove_file(socket_path());
}
