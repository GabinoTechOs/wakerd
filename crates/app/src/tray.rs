//! Icono de la bandeja de Windows.
use crate::{present, render, Shared, TrayWindow};
use slint::ComponentHandle;
use std::{
    cell::{Cell, RefCell},
    sync::Arc,
    time::{Duration, Instant},
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use wakerd_core::i18n::t;

struct Tray {
    icon: TrayIcon,
    open: MenuItem,
    settings: MenuItem,
    quit: MenuItem,
}

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
    static BLURRED: Cell<Option<Instant>> = const { Cell::new(None) };
}

const OPEN: &str = "open";
const SETTINGS: &str = "settings";
const QUIT: &str = "quit";

/// Aro gris sin pendientes; disco ámbar cuando algo te espera.
fn icon(active: bool) -> Result<Icon, tray_icon::BadIcon> {
    const N: i32 = 32;
    let mut px = Vec::with_capacity((N * N * 4) as usize);
    for y in 0..N {
        for x in 0..N {
            let d = (((2 * x + 1 - N).pow(2) + (2 * y + 1 - N).pow(2)) as f32).sqrt() / 2.0;
            let outer = (14.5 - d).clamp(0.0, 1.0);
            let (rgb, a) = if active {
                ([0xf2, 0xa5, 0x2b], outer)
            } else {
                ([0x9a, 0xa0, 0xac], outer * (d - 9.5).clamp(0.0, 1.0))
            };
            px.extend_from_slice(&rgb);
            px.push((a * 255.0) as u8);
        }
    }
    Icon::from_rgba(px, N as u32, N as u32)
}

/// Refresca icono, texto emergente y menú en el idioma activo.
pub fn update(n: usize, heading: &str) {
    let t = t();
    TRAY.with_borrow(|tray| {
        let Some(tray) = tray else { return };
        let _ = tray.icon.set_icon(icon(n > 0).ok());
        let _ = tray.icon.set_tooltip(Some(if heading == "Wakerd" { heading.to_owned() } else { format!("Wakerd: {heading}") }));
        tray.open.set_text(t.menu_open);
        tray.settings.set_text(t.settings);
        tray.quit.set_text(t.menu_quit);
    });
}

/// El clic en el icono quita primero el foco a la ventana y la oculta. Sin esta
/// marca, ese mismo clic la volvería a abrir.
pub fn hidden_by_blur() {
    BLURRED.set(Some(Instant::now()));
}

/// Coloca la ventana junto al icono, sin salirse de la pantalla.
pub fn place(ui: &TrayWindow) {
    use slint::winit_030::WinitWindowAccessor;
    let size = ui.window().size();
    let (w, h) = (f64::from(size.width), f64::from(size.height));
    let rect = TRAY.with_borrow(|t| t.as_ref().and_then(|t| t.icon.rect()));
    let screen = ui
        .window()
        .with_winit_window(|win| win.primary_monitor().or_else(|| win.current_monitor()))
        .flatten()
        .map(|m| (f64::from(m.size().width), f64::from(m.size().height)));
    let (x, y) = match (rect, screen) {
        (Some(r), _) => {
            let above = r.position.y - h - 8.0;
            // Barra abajo: encima del icono. Barra arriba: debajo.
            let y = if above >= 0.0 { above } else { r.position.y + f64::from(r.size.height) + 8.0 };
            (r.position.x + f64::from(r.size.width) / 2.0 - w / 2.0, y)
        }
        (None, Some((sw, sh))) => (sw - w - 12.0, sh - h - 60.0),
        (None, None) => return,
    };
    let x = screen.map_or(x, |(sw, _)| x.min(sw - w - 8.0)).max(8.0);
    ui.window().set_position(slint::PhysicalPosition::new(x as i32, y as i32));
}

pub fn create(ui: &TrayWindow, state: Shared) -> Result<(), Box<dyn std::error::Error>> {
    let t = t();
    let open = MenuItem::with_id(OPEN, t.menu_open, true, None);
    let settings = MenuItem::with_id(SETTINGS, t.settings, true, None);
    let quit = MenuItem::with_id(QUIT, t.menu_quit, true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &settings, &PredefinedMenuItem::separator(), &quit])?;
    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Wakerd")
        .with_icon(icon(false)?)
        .build()?;
    TRAY.set(Some(Tray { icon, open, settings, quit }));

    let w = ui.as_weak();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| {
        let id = e.id.0;
        let state = state.clone();
        let _ = w.upgrade_in_event_loop(move |ui| match id.as_str() {
            QUIT => {
                // Lo pospuesto en el último instante también se guarda.
                let _ = wakerd::save_state(&crate::lock(&state).store.save());
                TRAY.take(); // sin esto el icono queda huérfano en la bandeja
                let _ = slint::quit_event_loop();
            }
            SETTINGS => {
                ui.invoke_go(1);
                present(&ui);
            }
            _ => {
                render(&ui, &state);
                present(&ui);
            }
        });
    })));

    let w = ui.as_weak();
    TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
            let _ = w.upgrade_in_event_loop(|ui| {
                let just_hidden = BLURRED.take().is_some_and(|t| t.elapsed() < Duration::from_millis(400));
                if ui.window().is_visible() {
                    let _ = ui.hide();
                } else if !just_hidden {
                    present(&ui);
                }
            });
        }
    }));
    Ok(())
}
