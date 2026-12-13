//! macOS: окно через winit, пути в ~/Library, один экземпляр через unix-сокет,
//! диалоги и настройки — через osascript и defaults, автозапуск — через LaunchAgent.
//! Трея нет, поэтому закрытие окна закрывает приложение.

// `msg_send!` из objc раскрывается с `cfg(cargo-clippy)`, которого нет в наборе
// check-cfg нашего крейта. Без этого clippy с `-D warnings` (так его гоняет CI проекта)
// падает на каждом вызове. Разрешаем только в этом модуле.
#![allow(unexpected_cfgs)]

use slint::winit_030::WinitWindowAccessor;
use std::io::Read;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Как имя бандла и label у LaunchAgent.
const APP_ID: &str = "yamusic-rs";
/// Обратный домен для LaunchAgent.
const BUNDLE_ID: &str = "ru.yamusic.rs";

/// На macOS имя аудиопотока берётся из бандла, подменять переменные окружения не нужно.
/// Функция есть ради единого набора `sys`-вызовов на всех платформах.
#[allow(dead_code)]
pub fn audio_identity() {}

pub fn created(w: &slint::Window) -> bool {
    w.with_winit_window(|_| ()).is_some()
}

/// Настроить нативное окно: прозрачный тайтлбар и контент под ним.
///
/// Без этого над приложением висит серая полоса системного заголовка. winit умеет
/// это только через билдер окна, а окно создаёт Slint, поэтому обращаемся к NSWindow
/// напрямую: `titlebarAppearsTransparent` + `fullSizeContentView` дают ровно тот вид,
/// что у официального клиента — «светофор» лежит поверх своего фона, а полоса под
/// заголовок зарезервирована в UI (`top: 32px`).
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
    // Правку NSWindow откладываем на следующий оборот главной очереди: сделанная внутри
    // обработчика событий winit, она порождает вложенное событие и winit падает с
    // «tried to handle event while another event is currently being handled».
    dispatch::Queue::main().exec_async(move || unsafe {
        use objc::runtime::Object;
        use objc::{msg_send, sel, sel_impl};
        let view = view as *mut Object;
        let window: *mut Object = msg_send![view, window];
        if window.is_null() {
            return;
        }
        let _: () = msg_send![window, setTitlebarAppearsTransparent: true];
        // Отдельного setFullSizeContentView: у NSWindow нет — это бит в styleMask
        // (NSWindowStyleMaskFullSizeContentView = 1 << 15).
        let mask: u64 = msg_send![window, styleMask];
        let _: () = msg_send![window, setStyleMask: mask | (1u64 << 15)];
        // NSWindowTitleHidden: заголовок не нужен, приложение и так подписано в Dock.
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

/// Системной настройки «строк за щелчок колёсика» нет, шаг остаётся шагом Slint.
pub fn wheel_px(_horizontal: bool) -> Option<f32> {
    None
}

/// Монитор с окном целиком. В отличие от Linux, macOS знает монитор всегда.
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

/// Экранировать строку для вставки в литерал AppleScript.
fn as_escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Выполнить AppleScript и вернуть stdout. None — скрипт не отработал или отменили.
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

/// Показать файл в Finder с выделением, а не просто открыть папку.
pub fn reveal_file(path: &str) {
    if let Ok(mut child) = Command::new("open").arg("-R").arg(path).stdout(Stdio::null()).stderr(Stdio::null()).spawn() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
}

/// Вернуть системе неиспользуемые страницы: `malloc_zone_pressure_relief` с нулевой зоной
/// обходит все зоны процесса. В отличие от `malloc_trim` на glibc, это безопасно звать всегда.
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

/// `defaults read -g AppleInterfaceStyle` отвечает «Dark» только в тёмной теме:
/// ключа нет — тема светлая, как Windows без ключа в реестре.
pub fn system_light_theme() -> bool {
    let out = Command::new("defaults").args(["read", "-g", "AppleInterfaceStyle"]).stderr(Stdio::null()).output();
    !matches!(out, Ok(o) if o.status.success() && String::from_utf8_lossy(&o.stdout).trim() == "Dark")
}

/// Предпочитаемые языки из `AppleLanguages`: там список вида `("ru-RU", "en-US")`.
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

/// `~/Library/Application Support` — сюда macOS кладёт данные приложений.
pub fn config_base() -> PathBuf {
    home().join("Library").join("Application Support")
}

/// `~/Library/Caches` — кэши, которые система вправе чистить сама.
pub fn cache_base() -> PathBuf {
    home().join("Library").join("Caches")
}

/// Папка «Музыка». В Finder она локализована, но на диске всегда ~/Music.
pub fn music_dir() -> PathBuf {
    home().join("Music")
}

pub fn hostname() -> Option<String> {
    let out = Command::new("hostname").stderr(Stdio::null()).output().ok()?;
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (!name.is_empty()).then_some(name)
}

thread_local! {
    /// Буфер обмена macOS живёт в pasteboard и переживает процесс, но объект arboard
    /// держим, чтобы не пересоздавать соединение на каждое копирование.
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

/// Положить в буфер обмена картинку RGBA.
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

/// Экранировать строку для XML-плашета LaunchAgent.
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

pub fn autostart_enabled() -> bool {
    autostart_file().exists()
}

/// Записать LaunchAgent: он подхватывается при следующем входе в систему.
/// Запускаемся с окном, а не скрытыми — трея на macOS нет.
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

/// Сокет единственного экземпляра в приватной временной папке пользователя.
fn socket_path() -> PathBuf {
    let uid = unsafe { libc_getuid() };
    std::env::temp_dir().join(format!("{APP_ID}-{uid}.sock"))
}

extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

static LISTENER: Mutex<Option<UnixListener>> = Mutex::new(None);

/// Занять сокет единственного экземпляра. Сокет остаётся на диске и после падения,
/// поэтому занятый, но молчащий файл считается брошенным.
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
        // Нет доступа к папке — работаем без проверки второго запуска.
        Err(_) => return true,
    };
    *LISTENER.lock().unwrap() = Some(listener);
    true
}

/// Второй запуск: попросить работающий экземпляр показать окно.
pub fn wake_existing() {
    use std::io::Write;
    if let Ok(mut s) = UnixStream::connect(socket_path()) {
        let _ = s.write_all(b"show");
    }
}

/// Звать `f` из фонового потока, когда второй запуск просит показать окно.
/// Пустое соединение — это проверка из `claim_instance`, на неё не реагируем.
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
