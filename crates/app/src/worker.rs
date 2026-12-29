//! Hilo único de sondeo. Sin runtime asíncrono: casi todo el tiempo duerme.
use crate::{
    lock, now,
    platform::{self, Notice},
    present, render, Shared, Status, TrayWindow,
};
use chrono::Timelike;
use std::{
    sync::{mpsc, Arc},
    time::Duration,
};
use wakerd_core::{
    forge::{Forge, Snapshot},
    host::Host,
    http::{Client, HttpError, Transport},
    i18n::t,
    model::{Ci, Item, Reason},
    poll::Cadence,
    settings::Settings,
    store::{Event, Saved, Store, Wake},
};

pub enum Msg {
    Refresh,
    /// Cambió la lista de cuentas.
    Reload,
    /// Cambió algo que hay que guardar.
    Save,
}

struct Account {
    id: String,
    forge: Box<dyn Forge>,
    cadence: Cadence,
    /// `None`: token rechazado; solo se reintenta a mano.
    next: Option<u64>,
    error: Option<Problem>,
}

#[derive(Clone)]
enum Problem {
    Http(HttpError),
    Server(String),
    NoToken,
}

type Failures = Vec<(String, Problem)>;

fn open_accounts(http: &Arc<dyn Transport>) -> (Vec<Account>, Failures) {
    let (mut ok, mut bad) = (vec![], vec![]);
    for a in wakerd::accounts() {
        let id = a.id();
        let Ok(host) = Host::parse(&a.host) else { continue };
        match wakerd::token(&id) {
            Ok(t) => ok.push(Account {
                forge: wakerd::forge(host, t, http.clone()),
                cadence: Cadence::new(60),
                next: Some(0),
                error: None,
                id,
            }),
            Err(keyring::Error::NoEntry) => bad.push((id, Problem::NoToken)),
            Err(e) => bad.push((id, Problem::Server(e.to_string()))),
        }
    }
    (ok, bad)
}

pub fn spawn(state: Shared, ui: slint::Weak<TrayWindow>, inbox: mpsc::Receiver<Msg>) {
    std::thread::spawn(move || {
        let http: Arc<dyn Transport> = Arc::new(Client::new());
        let (mut accounts, mut failures) = open_accounts(&http);
        let mut outbox = Outbox::default();
        let mut saved = lock(&state).store.save();

        loop {
            let mut events = vec![];
            for a in accounts.iter_mut().filter(|a| a.next.is_some_and(|n| n <= now())) {
                match a.forge.fetch() {
                    Ok(s) => {
                        a.error = s.warnings.first().cloned().map(Problem::Server);
                        events.extend(lock(&state).store.apply(&a.id, s, now()));
                        a.next = Some(now() + a.cadence.ok());
                    }
                    Err(e) => {
                        a.next = a.cadence.failed(&e).map(|s| now() + s);
                        a.error = Some(Problem::Http(e));
                    }
                }
            }
            {
                let mut s = lock(&state);
                events.extend(s.store.tick(now()));
                let problem = accounts
                    .iter()
                    .find_map(|a| Some((a.id.clone(), a.error.clone()?)))
                    .or_else(|| failures.first().cloned());
                s.status = match problem {
                    None if accounts.is_empty() => Status::NoAccounts,
                    None => Status::UpToDate,
                    Some((id, Problem::Http(e))) => Status::Failed(id, e),
                    Some((id, Problem::NoToken)) => Status::NoToken(id),
                    Some((id, Problem::Server(e))) => Status::Raw(id, e),
                };
            }
            save_if_changed(&state, &mut saved);
            if !refresh_ui(&state, &ui) {
                return;
            }
            outbox.deliver(&events, &state, &ui);

            // Como mucho 60 s, para que los plazos no se retrasen.
            let next = accounts.iter().filter_map(|a| a.next).min();
            let deadline = now() + next.map_or(60, |n| n.saturating_sub(now()).clamp(1, 60));
            loop {
                match inbox.recv_timeout(Duration::from_secs(deadline.saturating_sub(now()))) {
                    Ok(Msg::Save) => {
                        save_if_changed(&state, &mut saved);
                        continue;
                    }
                    Ok(Msg::Refresh) => accounts.iter_mut().for_each(|a| a.next = Some(0)),
                    Ok(Msg::Reload) => (accounts, failures) = open_accounts(&http),
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                }
                break;
            }
        }
    });
}

fn save_if_changed(state: &Shared, last: &mut Saved) {
    let current = lock(state).store.save();
    if current != *last && wakerd::save_state(&current).is_ok() {
        *last = current;
    }
}

fn refresh_ui(state: &Shared, ui: &slint::Weak<TrayWindow>) -> bool {
    let state = state.clone();
    ui.upgrade_in_event_loop(move |ui| render(&ui, &state)).is_ok()
}

// ---------- Avisos ----------

/// Más avisos que estos a la vez se resumen en uno.
const MAX_AT_ONCE: usize = 3;

#[derive(Default)]
struct Outbox {
    /// Hubo novedades durante «No molestar».
    held: bool,
}

impl Outbox {
    fn deliver(&mut self, events: &[Event], state: &Shared, ui: &slint::Weak<TrayWindow>) {
        let hour = chrono::Local::now().hour() as u8;
        let notices = {
            let s = lock(state);
            self.plan(events, &s.store, &s.settings, hour)
        };
        for n in notices {
            let ui = ui.clone();
            platform::notify(n, move || {
                let _ = ui.upgrade_in_event_loop(|ui| present(&ui));
            });
        }
    }

    fn plan(&mut self, events: &[Event], store: &Store, settings: &Settings, hour: u8) -> Vec<Notice> {
        if !settings.notify {
            self.held = false;
            return vec![];
        }
        let visible = |i: &&Item| !settings.muted.contains(i.repo_key());
        let fresh: Vec<(&Event, &Item)> =
            events.iter().filter_map(|e| Some((e, store.get(e.key()).filter(visible)?))).collect();
        if settings.is_quiet(hour) {
            self.held |= !fresh.is_empty();
            return vec![];
        }
        let summary = std::mem::take(&mut self.held) || fresh.len() > MAX_AT_ONCE;
        if summary {
            let n = store.active().filter(visible).count();
            return if n == 0 {
                vec![]
            } else {
                vec![Notice { title: t().waiting(n), body: t().open_to_see.into(), key: None }]
            };
        }
        fresh.into_iter().map(|(e, i)| notice(e, i, settings.hide_titles)).collect()
    }
}

fn notice(e: &Event, i: &Item, hide: bool) -> Notice {
    let t = t();
    let title = match e {
        Event::New(_) => t.reason(i.reason),
        Event::Woke(_, Wake::At(_)) => t.pause_over,
        Event::Woke(_, Wake::Updated) => t.new_activity,
        Event::Woke(_, Wake::CiFinished) if i.ci == Ci::Unknown => t.ci_finished,
        Event::Woke(_, Wake::CiFinished) => t.ci(i.ci),
    };
    Notice {
        title: title.into(),
        body: if hide { t.open_to_see.into() } else { format!("{}\n{} #{}", i.title, i.repo, i.number) },
        key: (!hide).then(|| i.key.clone()),
    }
}

// ---------- Demo ----------

/// Simula que el CI termina 10 s después de posponer por CI, para poder ver el
/// recorrido completo sin cuentas.
pub fn spawn_demo(state: Shared, ui: slint::Weak<TrayWindow>) {
    std::thread::spawn(move || {
        let mut outbox = Outbox::default();
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let waiting = lock(&state).store.snoozed().any(|i| i.ci == Ci::Pending);
            let events = if waiting {
                std::thread::sleep(Duration::from_secs(8));
                lock(&state).store.apply("demo", demo(Ci::Passed), now())
            } else {
                lock(&state).store.tick(now())
            };
            if !events.is_empty() {
                if !refresh_ui(&state, &ui) {
                    return;
                }
                outbox.deliver(&events, &state, &ui);
            }
        }
    });
}

pub fn demo(first_ci: Ci) -> Snapshot {
    let d = [
        ("https://github.com/acme/payments/pull/482", "acme/payments", 482, "Retry webhooks with idempotency keys", "marta", Reason::ReviewRequested, first_ci, 2),
        ("https://gitlab.com/acme/payments/-/merge_requests/479", "acme/payments", 479, "Store amounts as integers", "alex", Reason::ChangesRequested, Ci::Passed, 26),
        ("https://github.com/acme/deploy/pull/61", "acme/deploy", 61, "Pin base image versions", "alex", Reason::CiFailed, Ci::Failed, 5),
        ("https://gitlab.com/acme/web/-/merge_requests/88", "acme/web", 88, "Drop the legacy polyfill", "luca", Reason::ReadyToMerge, Ci::Passed, 75),
    ];
    let items = d
        .into_iter()
        .map(|(key, repo, number, title, author, reason, ci, hours)| Item {
            key: key.into(),
            repo: repo.into(),
            number,
            title: title.into(),
            author: author.into(),
            reason,
            ci,
            // Redondeado al día para que no cambie entre consultas.
            updated_at: (chrono::Utc::now() - chrono::Duration::hours(hours)).format("%Y-%m-%dT%H:00:00Z").to_string(),
        })
        .collect();
    Snapshot { items, complete: true, warnings: vec![] }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (Store, Vec<Event>) {
        let mut s = Store::default();
        s.apply("d", Snapshot { complete: true, ..Default::default() }, 0);
        let ev = s.apply("d", demo(Ci::Passed), 0);
        (s, ev)
    }

    #[test]
    fn resume_las_rafagas_y_respeta_los_repos_silenciados() {
        let (s, ev) = store();
        let mut cfg = Settings::default();
        assert_eq!(ev.len(), 4);
        assert_eq!(Outbox::default().plan(&ev, &s, &cfg, 12).len(), 1, "cuatro a la vez se resumen");
        cfg.muted.insert("https://github.com/acme/payments".into());
        cfg.muted.insert("https://gitlab.com/acme/payments".into());
        let n = Outbox::default().plan(&ev, &s, &cfg, 12);
        assert_eq!(n.len(), 2);
        assert!(n.iter().all(|n| !n.body.contains("payments")));
        cfg.notify = false;
        assert!(Outbox::default().plan(&ev, &s, &cfg, 12).is_empty());
    }

    #[test]
    fn no_molestar_guarda_y_luego_resume_una_vez() {
        let (s, ev) = store();
        let cfg = Settings { quiet: true, quiet_from: 20, quiet_to: 8, ..Default::default() };
        let mut o = Outbox::default();
        assert!(o.plan(&ev[..1], &s, &cfg, 23).is_empty());
        assert!(o.plan(&[], &s, &cfg, 7).is_empty());
        assert_eq!(o.plan(&[], &s, &cfg, 8).len(), 1);
        assert!(o.plan(&[], &s, &cfg, 8).is_empty());
    }

    #[test]
    fn ocultar_titulos_no_filtra_nada() {
        let (s, ev) = store();
        let cfg = Settings { hide_titles: true, ..Default::default() };
        let n = &Outbox::default().plan(&ev[..1], &s, &cfg, 12)[0];
        assert!(!n.body.contains("acme") && n.key.is_none());
    }
}
