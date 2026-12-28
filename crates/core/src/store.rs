//! Máquina de estados: `Activo → Pospuesto(condición) → Activo → resuelto`.
use crate::{
    forge::Snapshot,
    model::{Ci, Item, Reason},
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Condición que despierta un elemento pospuesto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wake {
    /// Segundos Unix.
    At(u64),
    CiFinished,
    /// Cualquier actividad posterior (comentario, commit, revisión).
    Updated,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum State {
    Active,
    Snoozed { until: Wake, seen: String },
}

struct Entry {
    source: String,
    item: Item,
    state: State,
}

/// Lo mínimo para sobrevivir a un reinicio. Sin títulos ni autores.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct SavedEntry {
    source: String,
    reason: Reason,
    state: State,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Saved {
    entries: BTreeMap<String, SavedEntry>,
    sources: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Elemento nuevo o que cambió de motivo.
    New(String),
    /// Se cumplió la condición de un elemento pospuesto.
    Woke(String, Wake),
}

impl Event {
    pub fn key(&self) -> &str {
        match self {
            Self::New(k) | Self::Woke(k, _) => k,
        }
    }
}

#[derive(Default)]
pub struct Store {
    entries: BTreeMap<String, Entry>,
    seeded: BTreeSet<String>,
    /// Recuperado de disco y aún sin confirmar por el servidor.
    restored: BTreeMap<String, SavedEntry>,
}

impl Store {
    pub fn restore(saved: Saved) -> Self {
        Self { entries: BTreeMap::new(), seeded: saved.sources, restored: saved.entries }
    }

    pub fn save(&self) -> Saved {
        let mut entries = self.restored.clone();
        entries.extend(self.entries.iter().map(|(k, e)| {
            (k.clone(), SavedEntry { source: e.source.clone(), reason: e.item.reason, state: e.state.clone() })
        }));
        Saved { entries, sources: self.seeded.clone() }
    }

    /// Incorpora una consulta. La primera de cada cuenta no genera avisos, para
    /// no soltar una ráfaga; tras un reinicio sí se avisa de lo que cambió.
    pub fn apply(&mut self, source: &str, snap: Snapshot, now: u64) -> Vec<Event> {
        let first = self.seeded.insert(source.to_owned());
        let mut events = vec![];
        let mut present = HashSet::new();

        for item in snap.items {
            // Un mismo PR puede llegar por dos vías; gana la primera.
            if !present.insert(item.key.clone()) {
                continue;
            }
            let key = item.key.clone();
            let (before, state) = match (self.entries.remove(&key), self.restored.remove(&key)) {
                (Some(e), _) => (Some(e.item.reason), e.state),
                (None, Some(s)) => (Some(s.reason), s.state),
                (None, None) => (None, State::Active),
            };
            let news = before.map_or(!first, |r| r != item.reason);
            if news && state == State::Active {
                events.push(Event::New(key.clone()));
            }
            self.entries.insert(key, Entry { source: source.to_owned(), item, state });
        }
        if snap.complete {
            self.entries.retain(|k, e| e.source != source || present.contains(k));
            self.restored.retain(|_, e| e.source != source);
        }
        events.extend(self.tick(now));
        events
    }

    /// Despierta lo que toque. Se llama también sin red, para los plazos.
    pub fn tick(&mut self, now: u64) -> Vec<Event> {
        let mut out = vec![];
        for (k, e) in &mut self.entries {
            let State::Snoozed { until, seen } = &e.state else { continue };
            let wake = match until {
                Wake::At(t) => now >= *t,
                // `Unknown` también despierta: mejor avisar que callar para siempre.
                Wake::CiFinished => e.item.ci != Ci::Pending,
                Wake::Updated => e.item.updated_at != *seen,
            };
            if wake {
                out.push(Event::Woke(k.clone(), until.clone()));
                e.state = State::Active;
            }
        }
        out
    }

    /// Devuelve `false` si no existe o la condición ya se cumple.
    pub fn snooze(&mut self, key: &str, until: Wake) -> bool {
        let Some(e) = self.entries.get_mut(key) else { return false };
        if until == Wake::CiFinished && e.item.ci != Ci::Pending {
            return false;
        }
        e.state = State::Snoozed { until, seen: e.item.updated_at.clone() };
        true
    }

    /// Olvida una cuenta eliminada.
    pub fn forget(&mut self, source: &str) {
        self.entries.retain(|_, e| e.source != source);
        self.restored.retain(|_, e| e.source != source);
        self.seeded.remove(source);
    }

    pub fn active(&self) -> impl Iterator<Item = &Item> {
        self.entries.values().filter(|e| e.state == State::Active).map(|e| &e.item)
    }

    pub fn snoozed(&self) -> impl Iterator<Item = &Item> {
        self.entries.values().filter(|e| e.state != State::Active).map(|e| &e.item)
    }

    pub fn get(&self, key: &str) -> Option<&Item> {
        self.entries.get(key).map(|e| &e.item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(key: &str, ci: Ci, upd: &str) -> Item {
        Item {
            key: key.into(), repo: "a/b".into(), number: 1, title: "secreto".into(), author: "ana".into(),
            reason: Reason::ReviewRequested, ci, updated_at: upd.into(),
        }
    }
    fn snap(items: Vec<Item>) -> Snapshot {
        Snapshot { items, complete: true, warnings: vec![] }
    }

    #[test]
    fn primera_carga_silenciosa_y_luego_avisa() {
        let mut s = Store::default();
        assert!(s.apply("gh", snap(vec![item("1", Ci::Passed, "a")]), 0).is_empty());
        let ev = s.apply("gh", snap(vec![item("1", Ci::Passed, "a"), item("2", Ci::Passed, "a")]), 0);
        assert_eq!(ev, [Event::New("2".into())]);
    }

    #[test]
    fn despierta_cuando_termina_el_ci() {
        for fin in [Ci::Passed, Ci::Failed, Ci::Unknown] {
            let mut s = Store::default();
            s.apply("gh", snap(vec![item("1", Ci::Pending, "a")]), 0);
            assert!(s.snooze("1", Wake::CiFinished));
            assert_eq!(s.active().count(), 0);
            assert!(s.apply("gh", snap(vec![item("1", Ci::Pending, "b")]), 1).is_empty());
            let ev = s.apply("gh", snap(vec![item("1", fin, "b")]), 2);
            assert_eq!(ev, [Event::Woke("1".into(), Wake::CiFinished)]);
            assert_eq!(s.active().count(), 1);
        }
    }

    #[test]
    fn no_pospone_por_ci_si_ya_termino() {
        let mut s = Store::default();
        s.apply("gh", snap(vec![item("1", Ci::Passed, "a")]), 0);
        assert!(!s.snooze("1", Wake::CiFinished));
    }

    #[test]
    fn despierta_por_plazo_y_por_actividad() {
        let mut s = Store::default();
        s.apply("gh", snap(vec![item("1", Ci::Passed, "a"), item("2", Ci::Passed, "a")]), 0);
        s.snooze("1", Wake::At(100));
        s.snooze("2", Wake::Updated);
        assert!(s.tick(99).is_empty());
        assert_eq!(s.tick(100), [Event::Woke("1".into(), Wake::At(100))]);
        let ev = s.apply("gh", snap(vec![item("1", Ci::Passed, "a"), item("2", Ci::Passed, "z")]), 101);
        assert_eq!(ev, [Event::Woke("2".into(), Wake::Updated)]);
    }

    #[test]
    fn solo_resuelve_con_datos_completos_y_de_su_cuenta() {
        let mut s = Store::default();
        s.apply("gh", snap(vec![item("1", Ci::Passed, "a")]), 0);
        s.apply("gl", snap(vec![item("2", Ci::Passed, "a")]), 0);
        s.apply("gh", Snapshot { complete: false, ..Default::default() }, 1);
        assert_eq!(s.active().count(), 2);
        s.apply("gh", snap(vec![]), 2);
        assert_eq!(s.active().map(|i| i.key.as_str()).collect::<Vec<_>>(), ["2"]);
        s.forget("gl");
        assert_eq!(s.active().count(), 0);
    }

    #[test]
    fn sobrevive_a_un_reinicio() {
        let mut s = Store::default();
        s.apply("gh", snap(vec![item("1", Ci::Pending, "a"), item("2", Ci::Passed, "a")]), 0);
        s.snooze("1", Wake::CiFinished);
        let json = serde_json::to_string(&s.save()).unwrap();
        assert!(!json.contains("secreto"), "los títulos no van a disco");

        let mut s = Store::restore(serde_json::from_str(&json).unwrap());
        // Guardar antes de la primera consulta no pierde nada.
        assert_eq!(serde_json::to_string(&s.save()).unwrap(), json);
        let ev = s.apply("gh", snap(vec![item("1", Ci::Pending, "a"), item("2", Ci::Passed, "a"), item("3", Ci::Passed, "a")]), 5);
        assert_eq!(ev, [Event::New("3".into())], "solo avisa de lo ocurrido mientras estaba cerrada");
        assert_eq!(s.snoozed().count(), 1);
        let ev = s.apply("gh", snap(vec![item("1", Ci::Passed, "a")]), 6);
        assert_eq!(ev, [Event::Woke("1".into(), Wake::CiFinished)]);
    }
}
