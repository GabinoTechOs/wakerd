#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod card;
mod glass;
mod platform;
#[cfg(windows)]
mod tray;
mod worker;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::{
    rc::Rc,
    sync::{mpsc, Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use wakerd::AddError;
use wakerd_core::{
    host::Host,
    http::{Client, HttpError},
    i18n::{t, LANGS},
    model::{age, Ci, Item, Reason},
    settings::Settings,
    store::{Store, Wake},
};
use worker::Msg;

slint::include_modules!();

/// Se guarda sin traducir, para poder cambiar de idioma sin volver a consultar.
#[derive(Default)]
pub enum Status {
    #[default]
    NoAccounts,
    Checking,
    UpToDate,
    Demo,
    Failed(String, HttpError),
    NoToken(String),
    /// Mensaje literal del servidor o de Windows.
    Raw(String, String),
}

#[derive(Default)]
pub struct State {
    pub store: Store,
    pub status: Status,
    pub settings: Settings,
}

pub type Shared = Arc<Mutex<State>>;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Un hilo caído no debe dejar inservible la bandeja.
pub fn lock(s: &Shared) -> std::sync::MutexGuard<'_, State> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// Mañana a las 9:00, hora local.
fn tomorrow() -> u64 {
    (chrono::Local::now().date_naive() + chrono::Days::new(1))
        .and_hms_opt(9, 0, 0)
        .and_then(|d| d.and_local_timezone(chrono::Local).earliest())
        .and_then(|d| u64::try_from(d.timestamp()).ok())
        .unwrap_or_else(|| now() + 86_400)
}

fn model(v: Vec<String>) -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(v.into_iter().map(SharedString::from).collect::<Vec<_>>()))
}

fn row(i: &Item, now: u64) -> Row {
    let mut meta = format!("{} #{} · {}", i.repo, i.number, i.author);
    if let Some(a) = age(&i.updated_at, now) {
        meta = format!("{meta} · {a}");
    }
    Row {
        key: i.key.as_str().into(),
        reason: t().reason(i.reason).into(),
        title: i.title.as_str().into(),
        meta: meta.into(),
        ci: t().ci(i.ci).into(),
        tone: match i.reason {
            Reason::CiFailed => 1,
            Reason::ReadyToMerge => 2,
            Reason::ReviewRequested | Reason::ChangesRequested => 3,
        },
        ci_pending: i.ci == Ci::Pending,
    }
}

fn texts() -> Texts {
    let t = t();
    Texts {
        refresh: t.refresh.into(),
        snooze: t.snooze.into(),
        snooze_ci: t.snooze_ci.into(),
        snooze_updated: t.snooze_updated.into(),
        snooze_hour: t.snooze_hour.into(),
        snooze_tomorrow: t.snooze_tomorrow.into(),
        copy: t.copy_checkout.into(),
        copied: t.copied.into(),
        mute: t.mute_repo.into(),
        back: t.back.into(),
        settings: t.settings.into(),
        accounts: t.accounts.into(),
        add: t.add.into(),
        remove: t.remove.into(),
        notifications: t.notifications.into(),
        notify_on: t.notify_on.into(),
        hide_titles: t.hide_titles.into(),
        quiet: t.quiet.into(),
        quiet_from: t.quiet_from.into(),
        quiet_to: t.quiet_to.into(),
        general: t.general.into(),
        autostart: t.autostart.into(),
        hotkey: t.hotkey.into(),
        hotkey_taken: t.hotkey_taken.into(),
        language: t.menu_language.into(),
        muted: t.muted.into(),
        unmute: t.unmute.into(),
        self_hosted: t.self_hosted.into(),
        server: t.server.into(),
        label: t.label.into(),
        step_create: t.step_create.into(),
        help_github: t.help_github.into(),
        help_gitlab: t.help_gitlab.into(),
        open_page: t.open_page.into(),
        step_paste: t.step_paste.into(),
        token_safe: t.token_safe.into(),
        save: t.save.into(),
        checking: t.checking.into(),
        widget: t.widget.into(),
        widget_top: t.widget_top.into(),
        to_review: t.to_review.into(),
        to_merge: t.to_merge.into(),
        ci_failed: t.ci_failed.into(),
        show_all: t.show_all.into(),
    }
}

/// Repinta la lista y el icono. Solo se llama desde el hilo de la interfaz.
pub fn render(ui: &TrayWindow, state: &Shared) {
    let t = t();
    let now = now();
    let s = lock(state);
    let visible = |i: &&Item| !s.settings.muted.contains(i.repo_key());
    let mut items: Vec<&Item> = s.store.active().filter(visible).collect();
    // Primero lo que frena a otros; dentro de cada motivo, lo más antiguo.
    items.sort_by(|a, b| (a.reason, &a.updated_at).cmp(&(b.reason, &b.updated_at)));
    let mut rows: Vec<Row> = items.into_iter().map(|i| row(i, now)).collect();
    let snoozed = t.snoozed(s.store.snoozed().filter(visible).count());
    let n = rows.len();
    let (status, failed) = match &s.status {
        Status::NoAccounts => (t.no_accounts.to_owned(), false),
        Status::Checking => (t.checking.to_owned(), false),
        Status::UpToDate => (t.up_to_date.to_owned(), false),
        Status::Demo => (t.demo.to_owned(), false),
        Status::Failed(id, e) => (format!("{id}: {}", t.error(e)), true),
        Status::NoToken(id) => (format!("{id}: {}", t.err_no_token), true),
        Status::Raw(id, e) => (format!("{id}: {e}"), true),
    };
    // Con la lista vacía, un error o una consulta en curso no equivalen a «nada».
    let (heading, title, hint) = match &s.status {
        Status::NoAccounts => ("Wakerd".to_owned(), t.add_account, t.add_account_hint),
        Status::Checking if n == 0 => (t.checking.to_owned(), "", ""),
        _ if failed && n == 0 => (t.cant_check.to_owned(), "", t.cant_check_hint),
        _ => (t.waiting(n), t.idle, t.idle_hint),
    };
    ui.set_no_accounts(matches!(s.status, Status::NoAccounts));
    drop(s);

    let count = |tone| rows.iter().filter(|r| r.tone == tone).count();
    card::update(card::View {
        // Sola en el escritorio, «Wakerd» no diría qué hacer.
        heading: if ui.get_no_accounts() { title.to_owned() } else { heading.clone() },
        error: if failed { status.clone() } else { String::new() },
        top: rows.first().cloned(),
        total: n,
        review: count(3),
        failed: count(1),
        merge: count(2),
    });
    // Un filtro que se queda sin filas se quita solo.
    let filter = ui.get_filter();
    if filter != 0 && count(filter) > 0 {
        rows.retain(|r| r.tone == filter);
    } else {
        ui.set_filter(0);
    }

    #[cfg(windows)]
    tray::update(n, &heading);
    ui.set_heading(heading.into());
    ui.set_empty_title(title.into());
    ui.set_empty_hint(hint.into());
    ui.set_status(status.into());
    ui.set_has_error(failed);
    ui.set_snoozed(snoozed.into());
    ui.set_current(ui.get_current().clamp(0, (rows.len() as i32 - 1).max(0)));
    ui.set_rows(ModelRc::new(VecModel::from(rows)));
}

fn account_ids() -> Vec<String> {
    if wakerd::is_demo() {
        vec!["github.com".into(), "github.com · acme".into()]
    } else {
        wakerd::accounts().iter().map(wakerd::Account::id).collect()
    }
}

/// Vuelca ajustes y textos en la interfaz.
fn render_settings(ui: &TrayWindow, state: &Shared) {
    ui.global::<Tr>().set_t(texts());
    let s = lock(state).settings.clone();
    let mut langs = vec![t().menu_system.to_owned()];
    langs.extend(LANGS.iter().map(|l| l.name.to_owned()));
    ui.set_languages(model(langs));
    let pos = s.lang.as_deref().and_then(|c| LANGS.iter().position(|l| l.code == c));
    ui.set_language(pos.map_or(0, |i| i as i32 + 1));
    ui.set_accounts(model(account_ids()));
    ui.set_muted(model(s.muted.iter().map(|m| m.trim_start_matches("https://").to_owned()).collect()));
    ui.set_notify(s.notify);
    ui.set_hide_titles(s.hide_titles);
    ui.set_quiet(s.quiet);
    ui.set_quiet_from(s.quiet_from.min(23).into());
    ui.set_quiet_to(s.quiet_to.min(23).into());
    ui.set_hotkey(s.hotkey);
    ui.set_autostart(platform::autostart());
    ui.set_widget(s.widget);
    ui.set_widget_top(s.widget_top);
    card::apply(&s, texts());
}

/// Cambia ajustes, guarda y repinta. Si no se puede guardar, el cambio vale
/// igualmente hasta cerrar.
fn change(ui: &TrayWindow, state: &Shared, f: impl FnOnce(&mut Settings)) {
    let s = {
        let mut s = lock(state);
        f(&mut s.settings);
        s.settings.clone()
    };
    let _ = wakerd::save_settings(&s);
    render_settings(ui, state);
    render(ui, state);
}

fn choose_language(ui: &TrayWindow, state: &Shared, code: Option<&str>) {
    wakerd::apply_lang(code);
    change(ui, state, |s| s.lang = code.map(str::to_owned));
}

/// Muestra la ventana junto a la bandeja, con la lista completa, y le da el foco.
pub fn present(ui: &TrayWindow) {
    use slint::winit_030::WinitWindowAccessor;
    if ui.get_filter() != 0 {
        ui.invoke_show_only(0);
    }
    let _ = ui.show();
    #[cfg(windows)]
    tray::place(ui);
    ui.window().with_winit_window(|w| w.focus_window());
}

fn host_of(ui: &TrayWindow) -> String {
    match ui.get_platform() {
        0 => wakerd::GITHUB.to_owned(),
        1 => "gitlab.com".to_owned(),
        _ => ui.get_server().trim().to_owned(),
    }
}

fn add_error(e: AddError) -> String {
    let t = t();
    match e {
        AddError::Host => t.err_host.to_owned(),
        AddError::Token => t.err_token.to_owned(),
        AddError::ClassicToken => t.err_classic.to_owned(),
        AddError::Http(e) => t.error(&e),
        AddError::Save(m) => format!("{}: {m}", t.err_save),
    }
}

fn connect(ui: &TrayWindow, state: &Shared, tx: &mpsc::Sender<Msg>) {
    /// Clona lo necesario y pasa la ventana ya resuelta a cada respuesta.
    macro_rules! on {
        ($setter:ident, |$ui:ident, $state:ident, $tx:ident $(, $arg:ident)*| $body:expr) => {{
            let (weak, $state, $tx) = (ui.as_weak(), state.clone(), tx.clone());
            ui.$setter(move |$($arg),*| {
                let _ = (&$state, &$tx);
                if let Some($ui) = weak.upgrade() {
                    $body
                }
            });
        }};
    }

    on!(on_open, |ui, state, tx, key| {
        platform::open_link(&key);
        let _ = ui.hide();
    });
    on!(on_dismiss, |ui, state, tx| {
        let _ = ui.hide();
    });
    on!(on_show_only, |ui, state, tx, filter| {
        ui.set_filter(filter);
        ui.set_current(0);
        ui.set_snoozing(false);
        render(&ui, &state);
    });
    on!(on_refresh, |ui, state, tx| {
        let _ = tx.send(Msg::Refresh);
        if slint::Model::row_count(&ui.get_rows()) == 0 {
            lock(&state).status = Status::Checking;
        }
        render(&ui, &state);
    });
    on!(on_snooze, |ui, state, tx, key, until| {
        let until = match until.as_str() {
            "ci" => Wake::CiFinished,
            "updated" => Wake::Updated,
            "tomorrow" => Wake::At(tomorrow()),
            _ => Wake::At(now() + 3600),
        };
        lock(&state).store.snooze(&key, until);
        let _ = tx.send(Msg::Save);
        render(&ui, &state);
    });
    on!(on_copy, |ui, state, tx, key| {
        let cmd = lock(&state).store.get(&key).map(Item::checkout);
        let ok = cmd.is_some_and(|c| arboard::Clipboard::new().and_then(|mut b| b.set_text(c)).is_ok());
        ui.set_copied(ok);
        let w = ui.as_weak();
        slint::Timer::single_shot(std::time::Duration::from_secs(2), move || {
            if let Some(ui) = w.upgrade() {
                ui.set_copied(false);
            }
        });
    });
    on!(on_mute, |ui, state, tx, key| {
        let repo = lock(&state).store.get(&key).map(|i| i.repo_key().to_owned());
        if let Some(r) = repo {
            change(&ui, &state, |s| {
                s.muted.insert(r);
            });
        }
    });
    on!(on_unmute, |ui, state, tx, i| {
        change(&ui, &state, |s| {
            if let Some(m) = s.muted.iter().nth(i.max(0) as usize).cloned() {
                s.muted.remove(&m);
            }
        });
    });
    on!(on_settings_changed, |ui, state, tx| {
        if !wakerd::is_demo() && ui.get_autostart() != platform::autostart() {
            let _ = platform::set_autostart(ui.get_autostart());
        }
        ui.set_hotkey_taken(!platform::set_hotkey(ui.get_hotkey()));
        change(&ui, &state, |s| {
            s.notify = ui.get_notify();
            s.hide_titles = ui.get_hide_titles();
            s.quiet = ui.get_quiet();
            s.quiet_from = ui.get_quiet_from().clamp(0, 23) as u8;
            s.quiet_to = ui.get_quiet_to().clamp(0, 23) as u8;
            s.hotkey = ui.get_hotkey();
            s.widget = ui.get_widget();
            s.widget_top = ui.get_widget_top();
        });
    });
    on!(on_language_changed, |ui, state, tx, i| {
        let code = usize::try_from(i - 1).ok().and_then(|i| LANGS.get(i)).map(|l| l.code);
        choose_language(&ui, &state, code);
    });
    on!(on_remove_account, |ui, state, tx, i| {
        if let (false, Some(a)) = (wakerd::is_demo(), wakerd::accounts().get(i.max(0) as usize)) {
            if wakerd::remove(&a.id()).is_ok() {
                lock(&state).store.forget(&a.id());
                let _ = tx.send(Msg::Reload);
                render_settings(&ui, &state);
                render(&ui, &state);
            }
        }
    });
    on!(on_open_token_page, |ui, state, tx| {
        match Host::parse(&host_of(&ui)) {
            Ok(h) => {
                ui.set_add_message("".into());
                let _ = webbrowser::open(&wakerd::token_page(&h));
            }
            Err(_) => {
                ui.set_add_failed(true);
                ui.set_add_message(t().err_host.into());
            }
        }
    });
    on!(on_add_account, |ui, state, tx| {
        if ui.get_busy() || wakerd::is_demo() {
            return;
        }
        ui.set_busy(true);
        ui.set_add_message("".into());
        let (host, label, token) = (host_of(&ui), ui.get_label().to_string(), ui.get_token().to_string());
        let (w, state, tx) = (ui.as_weak(), state.clone(), tx.clone());
        std::thread::spawn(move || {
            let r = wakerd::verify_and_add(&host, &label, &token, Arc::new(Client::new()));
            let _ = w.upgrade_in_event_loop(move |ui| {
                ui.set_busy(false);
                match r {
                    Ok(excess) => {
                        ui.set_token("".into());
                        ui.set_label("".into());
                        lock(&state).status = Status::Checking;
                        let _ = tx.send(Msg::Reload);
                        render_settings(&ui, &state);
                        render(&ui, &state);
                        if excess {
                            ui.set_add_failed(false);
                            ui.set_add_message(t().excess.into());
                        } else {
                            ui.invoke_go(0);
                        }
                    }
                    Err(e) => {
                        ui.set_add_failed(true);
                        ui.set_add_message(add_error(e).into());
                    }
                }
            });
        });
    });
}

/// Ventana sin botón en la barra de tareas.
fn select_backend() -> Result<(), slint::PlatformError> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|a| {
            #[cfg(windows)]
            let a = {
                use slint::winit_030::winit::platform::windows::{CornerPreference, WindowAttributesExtWindows};
                // La tarjeta no debe robar el foco al salir; `present` lo pide aparte.
                // Esquinas redondas del sistema; Windows 10 no las tiene y lo ignora.
                a.with_skip_taskbar(true).with_active(false).with_corner_preference(CornerPreference::Round)
            };
            a
        })
        .select()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |f: &str| args.iter().any(|a| a == f);
    let demo_env = std::env::var("WAKERD_DEMO").is_ok_and(|v| v == "1" || v.eq_ignore_ascii_case("true"));
    if flag("--demo") || demo_env {
        wakerd::set_demo();
    } else if platform::single::already_running() {
        return Ok(());
    }

    let mut settings = wakerd::settings();
    // `--lang=it` manda sobre lo guardado.
    if let Some(l) = args.iter().find_map(|a| a.strip_prefix("--lang=")) {
        settings.lang = Some(l.to_owned());
    }
    wakerd::apply_lang(settings.lang.as_deref());

    select_backend()?;
    let ui = TrayWindow::new()?;
    if flag("--dark") {
        ui.invoke_force_dark();
    }
    let hotkey = settings.hotkey;
    let state: Shared = Arc::new(Mutex::new(State {
        store: Store::restore(wakerd::state()),
        settings,
        ..Default::default()
    }));
    let (tx, rx) = mpsc::channel();
    connect(&ui, &state, &tx);
    platform::register();

    if wakerd::is_demo() {
        let mut s = lock(&state);
        s.store.apply("demo", worker::demo(Ci::Pending), now());
        s.status = Status::Demo;
        drop(s);
        worker::spawn_demo(state.clone(), ui.as_weak());
    } else {
        if !wakerd::accounts().is_empty() {
            lock(&state).status = Status::Checking;
        }
        worker::spawn(state.clone(), ui.as_weak(), rx);
        let w = ui.as_weak();
        platform::single::listen(move || {
            let _ = w.upgrade_in_event_loop(|ui| present(&ui));
        });
    }

    #[cfg(windows)]
    tray::create(&ui, state.clone())?;
    let w = ui.as_weak();
    platform::init_hotkey(move || {
        let _ = w.upgrade_in_event_loop(|ui| if ui.window().is_visible() { drop(ui.hide()) } else { present(&ui) });
    });
    ui.set_hotkey_taken(!platform::set_hotkey(hotkey));

    card::create(&ui, &state, flag("--dark"))?;
    render(&ui, &state);
    render_settings(&ui, &state);
    if let Some(p) = args.iter().find_map(|a| a.strip_prefix("--page=")?.parse().ok()) {
        ui.invoke_go(p);
    }
    hide_on_blur(&ui);
    if !flag("--background") {
        // Con el bucle ya en marcha: antes no existe la ventana que hay que colocar.
        let w = ui.as_weak();
        slint::invoke_from_event_loop(move || {
            if let Some(ui) = w.upgrade() {
                present(&ui);
            }
        })?;
    }
    slint::run_event_loop_until_quit()?;
    Ok(())
}

/// Se cierra al hacer clic fuera, salvo durante el alta: hay que ir al
/// navegador a por el token y volver.
fn hide_on_blur(ui: &TrayWindow) {
    use slint::winit_030::{winit::event::WindowEvent, EventResult, WinitWindowAccessor};
    let w = ui.as_weak();
    let focused = Rc::new(std::cell::Cell::new(false));
    ui.window().on_winit_window_event(move |_, e| {
        if let WindowEvent::Focused(f) = e {
            // Solo cuenta perder un foco que se llegó a tener.
            let had = focused.replace(*f);
            if had && !*f {
                if let Some(ui) = w.upgrade().filter(|ui| ui.get_page() == 0) {
                    let _ = ui.hide();
                    #[cfg(windows)]
                    tray::hidden_by_blur();
                }
            }
        }
        EventResult::Propagate
    });
}
