//! Cuentas, preferencias y estado en disco. Los tokens van al Administrador de
//! credenciales; en los archivos nunca hay secretos.
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    fs, io,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};
use wakerd_core::{
    forge::Forge,
    github::GitHub,
    gitlab::GitLab,
    host::Host,
    http::{HttpError, Secret, Transport},
    settings::Settings,
    store::Saved,
};

const SERVICE: &str = "wakerd";
pub const GITHUB: &str = "github.com";

/// En modo demo no se lee ni se escribe nada del usuario.
static DEMO: AtomicBool = AtomicBool::new(false);

pub fn set_demo() {
    DEMO.store(true, Ordering::Relaxed);
}
pub fn is_demo() -> bool {
    DEMO.load(Ordering::Relaxed)
}

// ---------- Archivos ----------

fn config_file(name: &str) -> io::Result<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no encuentro la carpeta de configuración"))?;
    Ok(base.join("wakerd").join(name))
}

fn load<T: DeserializeOwned + Default>(name: &str) -> T {
    if is_demo() {
        return T::default();
    }
    let Ok(text) = config_file(name).and_then(fs::read_to_string) else { return T::default() };
    serde_json::from_str(&text).unwrap_or_else(|_| {
        // Dañado: se aparta en vez de sobrescribirlo sin más.
        if let (Ok(a), Ok(b)) = (config_file(name), config_file(&format!("{name}.bad"))) {
            let _ = fs::rename(a, b);
        }
        T::default()
    })
}

/// Escribe en un temporal y renombra, para no dejar archivos a medias.
fn store<T: Serialize>(name: &str, value: &T) -> io::Result<()> {
    if is_demo() {
        return Ok(());
    }
    let (file, tmp) = (config_file(name)?, config_file(&format!("{name}.tmp"))?);
    if let Some(d) = file.parent() {
        fs::create_dir_all(d)?;
    }
    fs::write(&tmp, serde_json::to_string_pretty(value)?)?;
    fs::rename(tmp, file)
}

pub fn settings() -> Settings {
    load("settings.json")
}
pub fn save_settings(s: &Settings) -> io::Result<()> {
    store("settings.json", s)
}
pub fn state() -> Saved {
    load("state.json")
}
pub fn save_state(s: &Saved) -> io::Result<()> {
    store("state.json", s)
}

/// Activa el idioma elegido o, si no hay, el primero disponible del sistema.
pub fn apply_lang(code: Option<&str>) {
    match code {
        Some(c) => wakerd_core::i18n::select([c]),
        None => {
            let sys: Vec<String> = sys_locale::get_locales().collect();
            wakerd_core::i18n::select(sys.iter().map(String::as_str));
        }
    }
}

// ---------- Cuentas ----------

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub host: String,
    /// Distingue varios tokens del mismo host (p. ej. uno por organización).
    #[serde(default)]
    pub label: String,
}

impl Account {
    pub fn new(host: &Host, label: &str) -> Self {
        Self { host: host.id(), label: wakerd_core::model::sanitize(label.trim(), 40) }
    }

    pub fn id(&self) -> String {
        if self.label.is_empty() {
            self.host.clone()
        } else {
            format!("{} · {}", self.host, self.label)
        }
    }
}

pub fn accounts() -> Vec<Account> {
    load("accounts.json")
}

fn entry(id: &str) -> keyring::Result<keyring::Entry> {
    keyring::Entry::new(SERVICE, id)
}

pub fn token(id: &str) -> keyring::Result<Secret> {
    entry(id)?.get_password().map(Secret::new)
}

pub fn add(account: &Account, token: &Secret) -> Result<(), Box<dyn std::error::Error>> {
    entry(&account.id())?.set_password(token.expose())?;
    let mut all = accounts();
    if !all.contains(account) {
        all.push(account.clone());
        store("accounts.json", &all)?;
    }
    Ok(())
}

pub fn remove(id: &str) -> Result<(), Box<dyn std::error::Error>> {
    match entry(id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => {}
        Err(e) => return Err(e.into()),
    }
    store("accounts.json", &accounts().into_iter().filter(|a| a.id() != id).collect::<Vec<_>>())?;
    Ok(())
}

pub fn forge(host: Host, token: Secret, http: Arc<dyn Transport>) -> Box<dyn Forge> {
    if host.id() == GITHUB {
        Box::new(GitHub::new(token, http))
    } else {
        Box::new(GitLab::new(host, token, http))
    }
}

// ---------- Alta ----------

#[derive(Debug)]
pub enum AddError {
    Host,
    Token,
    ClassicToken,
    Http(HttpError),
    Save(String),
}

/// Página de creación del token con los permisos ya elegidos.
pub fn token_page(host: &Host) -> String {
    if host.id() == GITHUB {
        host.endpoint(
            "settings/personal-access-tokens/new?name=Wakerd&description=Read-only&expires_in=90\
             &pull_requests=read&statuses=read&actions=read",
        )
    } else {
        host.endpoint("-/user_settings/personal_access_tokens?name=Wakerd&scopes=read_api")
    }
}

pub fn check_token(host: &Host, raw: &str) -> Result<Secret, AddError> {
    let t = raw.trim();
    if t.len() < 16 || !t.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(AddError::Token);
    }
    if host.id() == GITHUB && t.starts_with("ghp_") {
        return Err(AddError::ClassicToken);
    }
    Ok(Secret::new(t.to_owned()))
}

/// Comprueba el token contra el servidor y solo entonces lo guarda. Devuelve
/// `true` si tiene más permisos de los necesarios.
pub fn verify_and_add(host: &str, label: &str, raw: &str, http: Arc<dyn Transport>) -> Result<bool, AddError> {
    let host = Host::parse(host).map_err(|_| AddError::Host)?;
    let token = check_token(&host, raw)?;
    forge(host.clone(), token.clone(), http.clone()).fetch().map_err(AddError::Http)?;
    // Si no se pueden leer los scopes no se bloquea el alta.
    let excess = host.id() != GITHUB
        && GitLab::new(host.clone(), token.clone(), http)
            .token_info()
            .ok()
            .and_then(|r| serde_json::from_str::<serde_json::Value>(&r.body).ok())
            .and_then(|v| Some(v["scopes"].as_array()?.iter().any(|s| s != "read_api")))
            .unwrap_or(false);
    add(&Account::new(&host, label), &token).map_err(|e| AddError::Save(e.to_string()))?;
    Ok(excess)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valida_el_token_antes_de_enviarlo() {
        let gh = Host::parse(GITHUB).unwrap();
        assert!(matches!(check_token(&gh, "ghp_aaaaaaaaaaaaaaaaaaaa"), Err(AddError::ClassicToken)));
        assert!(matches!(check_token(&gh, "hola mundo que tal estás"), Err(AddError::Token)));
        assert!(matches!(check_token(&gh, "aaaaaaaaaaaaaaaa\r\nX: y"), Err(AddError::Token)));
        assert_eq!(check_token(&gh, " github_pat_aaaaaaaaaaa\n").unwrap().expose(), "github_pat_aaaaaaaaaaa");
    }

    #[test]
    fn paginas_de_token() {
        assert!(token_page(&Host::parse(GITHUB).unwrap()).starts_with("https://github.com/settings/personal-access-tokens/new?"));
        assert_eq!(
            token_page(&Host::parse("x.es/git").unwrap()),
            "https://x.es/git/-/user_settings/personal_access_tokens?name=Wakerd&scopes=read_api"
        );
    }

    #[test]
    fn cuentas_del_mismo_host_no_chocan() {
        let h = Host::parse(GITHUB).unwrap();
        assert_ne!(Account::new(&h, "").id(), Account::new(&h, "acme").id());
    }
}
