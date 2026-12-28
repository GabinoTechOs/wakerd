//! Tarjeta del escritorio. Vive en el hilo de la interfaz, igual que la bandeja.
use crate::{
    glass::{self, Backdrop, Pane, Ripple},
    lock, platform, present, CardWindow, Row, Shared, Texts, Tr, TrayWindow,
};
use slint::{
    winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor},
    CloseRequestResponse, ComponentHandle, Image, PhysicalPosition, Timer, TimerMode,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant, SystemTime},
};
use wakerd_core::settings::Settings;

thread_local! {
    static CARD: RefCell<Option<CardWindow>> = const { RefCell::new(None) };
    /// Última posición puesta por el programa: no es una elección del usuario.
    static PLACED: Cell<Option<(i32, i32)>> = const { Cell::new(None) };
    static BACKDROP: RefCell<Option<(BackdropKey, Backdrop)>> = const { RefCell::new(None) };
    static RIPPLES: RefCell<Vec<(f32, f32, Instant)>> = const { RefCell::new(vec![]) };
    static FRAMES: Timer = Timer::default();
}

/// Fecha del fondo de pantalla y tamaño del monitor: si cambian, se rehace.
type BackdropKey = (Option<SystemTime>, (u32, u32));

fn load_backdrop(monitor: (u32, u32)) -> Backdrop {
    platform::wallpaper()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|d| Image::load_from_data(&d, None).ok()?.to_rgba8())
        .and_then(|i| Backdrop::new(&i, monitor))
        .unwrap_or_else(|| Backdrop::plain(platform::desktop_color().unwrap_or([128; 3]).map(|v| f32::from(v) / 255.0)))
}

/// Pinta el cristal según el sitio que ocupa la tarjeta en su monitor.
fn paint(card: &CardWindow) {
    let geometry = card
        .window()
        .with_winit_window(|w| {
            let m = w.current_monitor().or_else(|| w.primary_monitor())?;
            let p = w.outer_position().ok()?;
            Some(((p.x - m.position().x, p.y - m.position().y), (m.size().width, m.size().height)))
        })
        .flatten();
    let (Some((origin, monitor)), size) = (geometry, card.window().size()) else { return };
    if size.width == 0 || size.height == 0 {
        return;
    }
    let modified = platform::wallpaper().and_then(|p| std::fs::metadata(p).ok()?.modified().ok());
    let key = (modified, monitor);
    let ripples: Vec<Ripple> = RIPPLES.with_borrow_mut(|r| {
        r.retain(|(_, _, t)| t.elapsed().as_secs_f32() < glass::RIPPLE);
        r.iter().map(|&(x, y, t)| Ripple { x, y, age: t.elapsed().as_secs_f32() }).collect()
    });
    BACKDROP.with_borrow_mut(|b| {
        if b.as_ref().is_none_or(|(k, _)| *k != key) {
            *b = Some((key, load_backdrop(monitor)));
        }
        if let Some((_, back)) = b {
            let pane =
                Pane { origin, size: (size.width, size.height), scale: card.window().scale_factor(), dark: card.get_dark() };
            card.set_glass(Image::from_rgba8_premultiplied(glass::render(back, &pane, &ripples)));
        }
    });
}

/// Empieza una onda. El reloj se para solo al apagarse la última.
fn ripple(card: &CardWindow, x: f32, y: f32) {
    if !platform::animations() {
        return;
    }
    RIPPLES.with_borrow_mut(|r| {
        // Con muchos toques seguidos se sueltan las más viejas.
        if r.len() >= 4 {
            r.remove(0);
        }
        r.push((x, y, Instant::now()));
    });
    let c = card.as_weak();
    FRAMES.with(|t| {
        if t.running() {
            return;
        }
        t.start(TimerMode::Repeated, Duration::from_millis(16), move || {
            if let Some(c) = c.upgrade() {
                paint(&c);
            }
            // El último fotograma ya se pintó en calma.
            if RIPPLES.with_borrow(Vec::is_empty) {
                FRAMES.with(Timer::stop);
            }
        });
    });
}

fn with(f: impl FnOnce(&CardWindow)) {
    // Se clona para no retener el préstamo si mostrar la ventana reentra aquí.
    if let Some(c) = CARD.with_borrow(|c| c.as_ref().map(CardWindow::clone_strong)) {
        f(&c);
    }
}

/// Monitor en coordenadas físicas del escritorio.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// Sitio elegido, ajustado para que quepa entera. Sin sitio, o si ese monitor ya
/// no está, arriba a la derecha del principal (el primero).
fn fit(wanted: Option<(i32, i32)>, (w, h): (i32, i32), areas: &[Area]) -> Option<(i32, i32)> {
    let inside = |a: &Area, (x, y): (i32, i32)| {
        let cx = x + w / 2;
        (a.x..a.x + a.w).contains(&cx) && (a.y..a.y + a.h).contains(&(y + 10))
    };
    let chosen = wanted.and_then(|p| areas.iter().find(|a| inside(a, p)).map(|a| (*a, p)));
    let (a, (x, y)) = match chosen {
        Some(c) => c,
        None => {
            let a = *areas.first()?;
            (a, (a.x + a.w - w - 16, a.y + 16))
        }
    };
    Some((x.min(a.x + a.w - w).max(a.x), y.min(a.y + a.h - h).max(a.y)))
}

fn place(card: &CardWindow, wanted: Option<(i32, i32)>) {
    let areas = card.window().with_winit_window(|w| {
        let primary = w.primary_monitor();
        let rest = w.available_monitors().filter(|m| Some(m) != primary.as_ref());
        primary
            .clone()
            .into_iter()
            .chain(rest)
            .map(|m| Area { x: m.position().x, y: m.position().y, w: m.size().width as i32, h: m.size().height as i32 })
            .collect::<Vec<_>>()
    });
    let size = card.window().size();
    if let Some(p) = areas.and_then(|a| fit(wanted, (size.width as i32, size.height as i32), &a)) {
        PLACED.set(Some(p));
        card.window().set_position(PhysicalPosition::new(p.0, p.1));
    }
}

/// Sin marco ni sombra del sistema: siguen otra curva y dejarían una caja
/// alrededor del cristal. Necesita la ventana ya creada.
fn frameless(card: &CardWindow) {
    #[cfg(windows)]
    card.window().with_winit_window(|w| {
        use slint::winit_030::winit::platform::windows::{CornerPreference, WindowExtWindows};
        w.set_corner_preference(CornerPreference::DoNotRound);
        w.set_border_color(None);
        w.set_undecorated_shadow(false);
    });
    #[cfg(not(windows))]
    let _ = card;
}

pub fn create(ui: &TrayWindow, state: &Shared, dark: bool) -> Result<(), slint::PlatformError> {
    let card = CardWindow::new()?;
    if dark {
        card.invoke_force_dark();
    }

    let w = ui.as_weak();
    card.on_open(move |filter| {
        let Some(ui) = w.upgrade() else { return };
        if ui.get_no_accounts() {
            if ui.get_page() != 2 {
                ui.invoke_go(2);
            }
        } else if ui.get_page() != 2 {
            // Con un alta a medias no se cambia de página: se perdería el token.
            ui.invoke_go(0);
        }
        present(&ui);
        ui.invoke_show_only(filter);
    });
    let (w, s) = (ui.as_weak(), state.clone());
    card.on_toggle_pin(move || {
        if let Some(ui) = w.upgrade() {
            crate::change(&ui, &s, |s| s.widget_top = !s.widget_top);
        }
    });
    let c = card.as_weak();
    card.on_touched(move |x, y| {
        if let Some(c) = c.upgrade() {
            ripple(&c, x, y);
        }
    });
    let c = card.as_weak();
    card.on_theme_changed(move || {
        if let Some(c) = c.upgrade() {
            paint(&c);
        }
    });
    let c = card.as_weak();
    card.on_drag(move || {
        if let Some(c) = c.upgrade() {
            c.window().with_winit_window(|w| w.drag_window());
        }
    });
    // Alt+F4 equivale a quitarla en Ajustes; si no, el interruptor mentiría.
    let (w, s) = (ui.as_weak(), state.clone());
    card.window().on_close_requested(move || {
        if let Some(ui) = w.upgrade() {
            crate::change(&ui, &s, |s| s.widget = false);
        }
        CloseRequestResponse::HideWindow
    });

    let (c, s, timer) = (card.as_weak(), state.clone(), Rc::new(Timer::default()));
    card.window().on_winit_window_event(move |_, e| {
        // El cristal enseña otro trozo del fondo según se mueve.
        if let (WindowEvent::Moved(p), Some(c)) = (e, c.upgrade()) {
            if p.x > -30_000 {
                paint(&c);
            }
        }
        match e {
            // Windows manda las ventanas minimizadas a -32000.
            WindowEvent::Moved(p) if p.x > -30_000 && PLACED.get() != Some((p.x, p.y)) => {
                let (pos, s) = ((p.x, p.y), s.clone());
                // Se guarda al soltar, no en cada píxel.
                timer.start(TimerMode::SingleShot, Duration::from_millis(400), move || {
                    let settings = {
                        let mut s = lock(&s);
                        s.settings.widget_pos = Some(pos);
                        s.settings.clone()
                    };
                    let _ = wakerd::save_settings(&settings);
                });
            }
            // Al crecer podría salirse por abajo.
            WindowEvent::Resized(_) => {
                let (c, s) = (c.clone(), s.clone());
                Timer::single_shot(Duration::ZERO, move || {
                    if let Some(c) = c.upgrade().filter(|c| c.window().is_visible()) {
                        frameless(&c);
                        let wanted = lock(&s).settings.widget_pos;
                        place(&c, wanted);
                        paint(&c);
                    }
                });
            }
            _ => {}
        }
        EventResult::Propagate
    });
    CARD.set(Some(card));
    Ok(())
}

pub struct View {
    pub heading: String,
    pub error: String,
    pub top: Option<Row>,
    pub total: usize,
    pub review: usize,
    pub failed: usize,
    pub merge: usize,
}

pub fn update(v: View) {
    with(|c| {
        c.set_heading(v.heading.into());
        c.set_error(v.error.into());
        c.set_top(v.top.unwrap_or_default());
        c.set_n_review(v.review as i32);
        c.set_n_failed(v.failed as i32);
        c.set_n_merge(v.merge as i32);
        c.set_total(v.total as i32);
        // De paso, por si cambió el fondo de pantalla.
        if c.window().is_visible() {
            paint(c);
        }
    });
}

/// Aplica textos y ajustes; la muestra u oculta si hace falta.
pub fn apply(s: &Settings, texts: Texts) {
    with(|c| {
        c.global::<Tr>().set_t(texts);
        c.set_pinned(s.widget_top);
        c.set_hide_titles(s.hide_titles);
        match (s.widget, c.window().is_visible()) {
            (true, false) => {
                if c.show().is_ok() {
                    place(c, s.widget_pos);
                }
            }
            (false, true) => {
                let _ = c.hide();
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAIN: Area = Area { x: 0, y: 0, w: 1920, h: 1080 };
    const LEFT: Area = Area { x: -1280, y: 0, w: 1280, h: 1024 };

    #[test]
    fn coloca_la_tarjeta_siempre_a_la_vista() {
        let size = (300, 174);
        assert_eq!(fit(None, size, &[MAIN]), Some((1604, 16)));
        assert_eq!(fit(Some((100, 200)), size, &[MAIN]), Some((100, 200)));
        // Al crecer junto al borde inferior, sube lo justo.
        assert_eq!(fit(Some((100, 1036)), size, &[MAIN]), Some((100, 906)));
        // Segundo monitor, y luego desconectado.
        assert_eq!(fit(Some((-900, 50)), size, &[MAIN, LEFT]), Some((-900, 50)));
        assert_eq!(fit(Some((-900, 50)), size, &[MAIN]), Some((1604, 16)));
        assert_eq!(fit(None, size, &[]), None);
    }
}
