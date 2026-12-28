//! Lo específico de Windows. En otros sistemas no hace nada, para poder
//! desarrollar la interfaz fuera de Windows.

/// Abre un enlace solo si pertenece a una cuenta configurada.
pub fn open_link(key: &str) {
    let ours = wakerd::accounts()
        .iter()
        .filter_map(|a| wakerd_core::host::Host::parse(&a.host).ok())
        .any(|h| h.owns(key));
    if ours {
        let _ = webbrowser::open(key);
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    /// Elemento que abre el clic; `None` = abrir Wakerd.
    pub key: Option<String>,
}

#[cfg(windows)]
mod imp {
    use super::Notice;
    use global_hotkey::{
        hotkey::{Code, HotKey, Modifiers},
        GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState,
    };
    use std::{cell::RefCell, io, path::PathBuf};
    use tauri_winrt_notification::Toast;
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};

    const APP_ID: &str = "Wakerd.App";
    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

    /// Sin este registro Windows descarta los avisos de una app sin instalador.
    pub fn register() {
        if let Ok((k, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(format!(r"Software\Classes\AppUserModelId\{APP_ID}")) {
            let _ = k.set_value("DisplayName", &"Wakerd");
        }
    }

    pub fn notify(n: Notice, show: impl Fn() + Send + 'static) {
        let key = n.key;
        let _ = Toast::new(APP_ID)
            .title(&n.title)
            .text1(&n.body)
            .on_activated(move |_| {
                match &key {
                    Some(k) => super::open_link(k),
                    None => show(),
                }
                Ok(())
            })
            .show();
    }

    /// Imagen que Windows ya tiene preparada como fondo de escritorio.
    pub fn wallpaper() -> Option<PathBuf> {
        std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join(r"Microsoft\Windows\Themes\TranscodedWallpaper"))
    }

    /// Color del escritorio cuando no hay imagen.
    pub fn desktop_color() -> Option<[u8; 3]> {
        let s: String = RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\Colors").ok()?.get_value("Background").ok()?;
        let mut n = s.split(' ').map(|v| v.parse().ok());
        Some([n.next()??, n.next()??, n.next()??])
    }

    /// «Efectos de animación» en Accesibilidad. Ante la duda, sí.
    pub fn animations() -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(r"Control Panel\Desktop")
            .and_then(|k| k.get_raw_value("UserPreferencesMask"))
            .ok()
            .and_then(|v| v.bytes.get(4).copied())
            .is_none_or(|b| b & 0x02 != 0)
    }

    pub fn autostart() -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(RUN)
            .and_then(|k| k.get_value::<String, _>("Wakerd"))
            .is_ok()
    }

    pub fn set_autostart(on: bool) -> io::Result<()> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
        if on {
            k.set_value("Wakerd", &format!("\"{}\" --background", std::env::current_exe()?.display()))
        } else {
            match k.delete_value("Wakerd") {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        }
    }

    thread_local! {
        static HOTKEYS: RefCell<Option<GlobalHotKeyManager>> = const { RefCell::new(None) };
    }

    /// Llamar una vez desde el hilo de la interfaz.
    pub fn init_hotkey(pressed: impl Fn() + Send + Sync + 'static) {
        HOTKEYS.set(GlobalHotKeyManager::new().ok());
        GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
            if e.state() == HotKeyState::Pressed {
                pressed();
            }
        }));
    }

    /// Devuelve `false` si otra aplicación ya usa el atajo.
    pub fn set_hotkey(on: bool) -> bool {
        let hk = HotKey::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::KeyW);
        HOTKEYS.with_borrow(|m| {
            let Some(m) = m else { return !on };
            let _ = m.unregister(hk);
            !on || m.register(hk).is_ok()
        })
    }
}

#[cfg(not(windows))]
mod imp {
    use super::Notice;

    pub fn register() {}
    pub fn notify(n: Notice, _show: impl Fn() + Send + 'static) {
        eprintln!("[aviso] {} | {}", n.title, n.body);
    }
    pub fn wallpaper() -> Option<std::path::PathBuf> {
        None
    }
    pub fn desktop_color() -> Option<[u8; 3]> {
        None
    }
    pub fn animations() -> bool {
        true
    }
    pub fn autostart() -> bool {
        false
    }
    pub fn set_autostart(_on: bool) -> std::io::Result<()> {
        Ok(())
    }
    pub fn init_hotkey(_pressed: impl Fn() + Send + Sync + 'static) {}
    pub fn set_hotkey(_on: bool) -> bool {
        true
    }
}

pub use imp::*;

/// Instancia única: la segunda pide a la primera que se muestre y termina.
pub mod single {
    use interprocess::local_socket::{prelude::*, GenericNamespaced, ListenerOptions, Name, Stream};
    use std::io;

    fn name() -> io::Result<Name<'static>> {
        let user = std::env::var("USERNAME").or_else(|_| std::env::var("USER")).unwrap_or_default();
        format!("wakerd-{user}").to_ns_name::<GenericNamespaced>()
    }

    /// `true` si ya había otra en marcha.
    pub fn already_running() -> bool {
        name().and_then(Stream::connect).is_ok()
    }

    /// Conectarse es la señal; no se lee nada de lo que envíen.
    pub fn listen(show: impl Fn() + Send + 'static) {
        let Ok(l) = name().and_then(|n| ListenerOptions::new().name(n).create_sync()) else { return };
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if conn.is_ok() {
                    show();
                } else {
                    // Evita un bucle ocupado si el canal queda roto.
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
            }
        });
    }
}
