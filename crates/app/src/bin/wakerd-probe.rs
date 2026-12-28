//! Consola de la prueba técnica: guarda tokens y comprueba qué permite cada uno.
use std::{sync::Arc, time::Instant};
use wakerd_core::{
    github::GitHub,
    gitlab::GitLab,
    host::Host,
    http::{Client, HttpError, Secret, Transport},
    i18n::{self, t},
    model::Ci,
};

const HELP: &str = "\
wakerd-probe add <host>      Guarda un token (se pide sin mostrarlo)
wakerd-probe remove <host>   Borra el token y la cuenta
wakerd-probe check           Comprueba todas las cuentas guardadas
wakerd-probe classic         Prueba un PAT clásico de GitHub sin guardarlo

<host>: github.com, gitlab.com o tu GitLab, p. ej. git.empresa.com";

type Res = Result<(), Box<dyn std::error::Error>>;

fn main() {
    // La consola de pruebas está solo en español.
    i18n::select(["es"]);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let r = match args[..] {
        ["add", h] => add(h),
        ["remove", h] => Host::parse(h).map_err(Into::into).and_then(|h| wakerd::remove(&h.id())),
        ["check"] => check(),
        ["classic"] => classic(),
        _ => {
            println!("{HELP}");
            return;
        }
    };
    if let Err(e) = r {
        eprintln!("Error: {e}");
        std::process::exit(1);
    }
}

fn ask() -> Result<Secret, Box<dyn std::error::Error>> {
    let t = rpassword::prompt_password("Token (no se muestra): ")?;
    let t = Secret::new(t.trim().to_owned());
    if t.expose().is_empty() || !t.expose().bytes().all(|b| b.is_ascii_graphic()) {
        return Err("el token está vacío o tiene caracteres no válidos".into());
    }
    Ok(t)
}

fn add(h: &str) -> Res {
    let host = Host::parse(h)?;
    if host.id() == wakerd::GITHUB {
        println!("Usa un token fine-grained de solo lectura. Permisos de repositorio:");
        println!("Pull requests, Commit statuses y Actions, todos en «Read-only».");
    } else {
        println!("Usa un token personal con el scope read_api y nada más.");
    }
    let token = wakerd::check_token(&host, ask()?.expose()).map_err(|e| format!("token no válido: {e:?}"))?;
    let http: Arc<dyn Transport> = Arc::new(Client::new());
    probe(&host, token.clone(), &http)?;
    wakerd::add(&wakerd::Account::new(&host, ""), &token)?;
    println!("Guardado en el Administrador de credenciales.");
    Ok(())
}

fn check() -> Res {
    let hosts = wakerd::accounts();
    if hosts.is_empty() {
        return Err("no hay cuentas. Añade una con: wakerd-probe add github.com".into());
    }
    let http: Arc<dyn Transport> = Arc::new(Client::new());
    for a in hosts {
        let id = a.id();
        println!("== {id}");
        let r = wakerd::token(&id)
            .map_err(Into::into)
            .and_then(|t| Ok::<_, Box<dyn std::error::Error>>((Host::parse(&a.host)?, t)))
            .and_then(|(h, t)| probe(&h, t, &http));
        if let Err(e) = r {
            println!("  [FALLO] {e}");
        }
    }
    Ok(())
}

fn probe(host: &Host, token: Secret, http: &Arc<dyn Transport>) -> Res {
    if host.id() != wakerd::GITHUB {
        match GitLab::new(host.clone(), token.clone(), http.clone()).token_info() {
            Ok(r) => {
                let v: serde_json::Value = serde_json::from_str(&r.body)?;
                println!("  Scopes: {} | caduca: {}", v["scopes"], v["expires_at"]);
                if v["scopes"].as_array().is_some_and(|s| s.iter().any(|x| x != "read_api")) {
                    println!("  [AVISO] el token tiene más permisos de los necesarios");
                }
            }
            Err(HttpError::Unauthorized) => return Err(HttpError::Unauthorized.into()),
            Err(e) => println!("  [AVISO] no se pudieron leer los scopes: {e}"),
        }
    }
    let t0 = Instant::now();
    let s = wakerd::forge(host.clone(), token, http.clone()).fetch()?;
    println!("  [OK] {} elementos en {} ms | completo: {}", s.items.len(), t0.elapsed().as_millis(), s.complete);
    for w in &s.warnings {
        println!("  [AVISO] {w}");
    }
    let hidden = s.items.iter().filter(|i| i.ci == Ci::Unknown).count();
    if hidden > 0 {
        println!("  [AVISO] {hidden} sin estado de CI: no tienen CI o el token no puede verlo");
    }
    for i in &s.items {
        println!("  {:<22} {} #{} {} (CI: {:?})", t().reason(i.reason), i.repo, i.number, i.title, i.ci);
    }
    Ok(())
}

/// Comprueba el sondeo condicional del endpoint que solo acepta PAT clásicos.
fn classic() -> Res {
    println!("Crea un PAT clásico solo con el scope notifications. No se guardará.");
    let gh = GitHub::new(ask()?, Arc::new(Client::new()));
    let scopes = gh.whoami()?.header("x-oauth-scopes").unwrap_or("").to_owned();
    println!("  Scopes: {scopes}");
    if scopes != "notifications" {
        println!("  [AVISO] debería tener solo «notifications»");
    }
    let r = gh.notifications(None)?;
    println!("  [OK] primera consulta: HTTP {} | X-Poll-Interval: {:?}", r.status, r.header("x-poll-interval"));
    if let Some(lm) = r.header("last-modified") {
        let r2 = gh.notifications(Some(lm))?;
        let same = r.header("x-ratelimit-remaining") == r2.header("x-ratelimit-remaining");
        println!("  [{}] segunda consulta: HTTP {} | cuota intacta: {same}", if r2.status == 304 { "OK" } else { "AVISO" }, r2.status);
    }
    Ok(())
}
