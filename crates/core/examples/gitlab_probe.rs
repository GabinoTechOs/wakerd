//! Sonda contra GitLab real.
//!
//! Sin token: comprueba rutas públicas y errores 401/404 en gitlab.com.
//! Con `GITLAB_TOKEN`: ejecuta el mismo `fetch` que la app y lista lo que te bloquea.
//!
//! ```text
//! cargo run -p wakerd-core --example gitlab_probe
//! $env:GITLAB_TOKEN="..." ; cargo run -p wakerd-core --example gitlab_probe
//! $env:GITLAB_HOST="https://gitlab.example.com/gitlab"
//! ```
//!
//! El token no se imprime. Hace falta el scope `read_api`.

use std::{env, sync::Arc};
use wakerd_core::{
    forge::Forge,
    gitlab::{encode_project_path, GitLab},
    host::Host,
    http::{Client, HttpError, Request, Secret, Transport},
};

fn main() {
    let host_raw = env::var("GITLAB_HOST").unwrap_or_else(|_| "gitlab.com".into());
    let host = Host::parse(&host_raw).unwrap_or_else(|e| {
        eprintln!("GITLAB_HOST no válido: {e}");
        std::process::exit(2);
    });
    let http: Arc<dyn Transport> = Arc::new(Client::new());
    println!("host {}", host.endpoint(""));

    if let Ok(token) = env::var("GITLAB_TOKEN") {
        let token = token.trim().to_owned();
        if token.is_empty() {
            eprintln!("GITLAB_TOKEN está vacío");
            std::process::exit(2);
        }
        authenticated(&host, Secret::new(token), &http);
    } else {
        println!("Sin GITLAB_TOKEN: solo rutas públicas y errores no autenticados.");
        unauthenticated(&host, &http);
    }
}

fn authenticated(host: &Host, token: Secret, http: &Arc<dyn Transport>) {
    let gl = GitLab::new(host.clone(), token.clone(), http.clone());
    match gl.token_info() {
        Ok(r) => {
            let v: serde_json::Value = serde_json::from_str(&r.body).unwrap_or_default();
            println!("token scopes={} expires_at={}", v["scopes"], v["expires_at"]);
        }
        Err(e) => println!("personal_access_tokens/self: {e}"),
    }
    match gl.fetch() {
        Ok(s) => {
            println!("fetch: {} elementos, completo={}", s.items.len(), s.complete);
            for w in &s.warnings {
                println!("  aviso: {w}");
            }
            for i in &s.items {
                println!("  {:?} {} !{} {} (CI {:?})", i.reason, i.repo, i.number, i.title, i.ci);
            }
        }
        Err(e) => {
            eprintln!("fetch: {e}");
            std::process::exit(1);
        }
    }

    // REST de contraste: mismas cabeceras, otros cuerpos.
    rest(http, host, Some(&token), "GET /user", "api/v4/user");
    rest(
        http,
        host,
        Some(&token),
        "GET /merge_requests?scope=reviews_for_me",
        "api/v4/merge_requests?state=opened&scope=reviews_for_me&per_page=5",
    );
    rest(
        http,
        host,
        Some(&token),
        "GET /merge_requests?scope=created_by_me",
        "api/v4/merge_requests?state=opened&scope=created_by_me&per_page=5",
    );
}

fn unauthenticated(host: &Host, http: &Arc<dyn Transport>) {
    rest(http, host, None, "GET /user", "api/v4/user");
    rest(http, host, None, "GET /personal_access_tokens/self", "api/v4/personal_access_tokens/self");
    rest(
        http,
        host,
        None,
        "GET /merge_requests?scope=assigned_to_me",
        "api/v4/merge_requests?state=opened&scope=assigned_to_me",
    );
    rest(
        http,
        host,
        None,
        "GET /merge_requests?reviewer_username=root",
        "api/v4/merge_requests?state=opened&reviewer_username=root",
    );
    let encoded = encode_project_path("gitlab-org/gitlab");
    rest(http, host, None, "GET /projects/:encoded", &format!("api/v4/projects/{encoded}"));
    rest(http, host, None, "GET /projects/:unencoded", "api/v4/projects/gitlab-org/gitlab");
    rest(
        http,
        host,
        None,
        "GET /projects/:id/merge_requests page 1",
        &format!("api/v4/projects/{encoded}/merge_requests?state=opened&per_page=2&page=1"),
    );
    rest(http, host, None, "GET /projects/missing", "api/v4/projects/this-project-does-not-exist-xyz-12345");

    graphql(http, host, None, "currentUser", r#"{"query":"query{currentUser{username}}"}"#);
    graphql(
        http,
        host,
        Some(&Secret::new("invalid-token-for-probe".into())),
        "invalid PRIVATE-TOKEN",
        r#"{"query":"query{currentUser{username}}"}"#,
    );
    graphql(
        http,
        host,
        None,
        "public MR",
        r#"{"query":"query{project(fullPath:\"gitlab-org/gitlab\"){mergeRequest(iid:\"287407\"){iid detailedMergeStatus headPipeline{status} reviewers(first:5){nodes{username mergeRequestInteraction{reviewState}}}}}}"}"#,
    );
}

fn rest(http: &Arc<dyn Transport>, host: &Host, token: Option<&Secret>, label: &str, path: &str) {
    let mut headers = vec![];
    if let Some(t) = token {
        headers.push(("private-token", t.expose().to_owned()));
    }
    match http.send(Request { url: host.endpoint(path), headers, json: None }) {
        Ok(r) => {
            println!(
                "{label}: HTTP {} next-page={:?} ratelimit-remaining={:?} body={}",
                r.status,
                r.header("x-next-page"),
                r.header("ratelimit-remaining"),
                clip(&r.body)
            );
        }
        Err(e) => println!("{label}: {e}"),
    }
}

fn graphql(http: &Arc<dyn Transport>, host: &Host, token: Option<&Secret>, label: &str, body: &str) {
    let mut headers = vec![];
    if let Some(t) = token {
        headers.push(("private-token", t.expose().to_owned()));
    }
    match http.send(Request { url: host.endpoint("api/graphql"), headers, json: Some(body) }) {
        Ok(r) => println!("GraphQL {label}: HTTP {} body={}", r.status, clip(&r.body)),
        Err(HttpError::Network(e)) => println!("GraphQL {label}: red {e}"),
        Err(e) => println!("GraphQL {label}: {e}"),
    }
}

fn clip(s: &str) -> String {
    let t = s.replace('\n', " ");
    if t.chars().count() > 220 { t.chars().take(220).chain(['…']).collect() } else { t }
}
