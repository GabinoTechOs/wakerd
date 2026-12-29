//! Pruebas contra gitlab.com real. Ignoradas por defecto: `cargo test -- --ignored`.
//! No usan token. Las rutas autenticadas se prueban con `examples/gitlab_probe.rs`.

use std::sync::Arc;
use wakerd_core::{
    forge::Forge,
    gitlab::{encode_project_path, GitLab},
    host::Host,
    http::{Client, HttpError, Request, Secret, Transport},
};

fn http() -> Arc<dyn Transport> {
    Arc::new(Client::new())
}

fn host() -> Host {
    Host::parse("gitlab.com").unwrap()
}

#[test]
#[ignore]
fn unauth_user_es_401() {
    let r = http()
        .send(Request { url: host().endpoint("api/v4/user"), headers: vec![], json: None })
        .unwrap();
    assert_eq!(r.status, 401);
    assert!(r.body.contains("401 Unauthorized"));
    assert!(r.header("ratelimit-remaining").is_some());
}

#[test]
#[ignore]
fn proyecto_publico_exige_path_codificado() {
    let ok = http()
        .send(Request {
            url: host().endpoint(&format!("api/v4/projects/{}", encode_project_path("gitlab-org/gitlab"))),
            headers: vec![],
            json: None,
        })
        .unwrap();
    assert_eq!(ok.status, 200);
    assert!(ok.body.contains("gitlab-org/gitlab"));

    let bad = http()
        .send(Request {
            url: host().endpoint("api/v4/projects/gitlab-org/gitlab"),
            headers: vec![],
            json: None,
        })
        .unwrap();
    assert_eq!(bad.status, 404);
}

#[test]
#[ignore]
fn lista_mrs_publica_pagina_con_cabeceras() {
    let r = http()
        .send(Request {
            url: host().endpoint(&format!(
                "api/v4/projects/{}/merge_requests?state=opened&per_page=2&page=1",
                encode_project_path("gitlab-org/gitlab")
            )),
            headers: vec![],
            json: None,
        })
        .unwrap();
    assert_eq!(r.status, 200);
    assert_eq!(r.header("x-next-page"), Some("2"));
    assert!(r.header("link").is_some_and(|l| l.contains("rel=\"next\"")));
    let v: serde_json::Value = serde_json::from_str(&r.body).unwrap();
    assert!(v[0]["iid"].is_number());
}

#[test]
#[ignore]
fn graphql_sin_token_deja_current_user_nulo() {
    let body = r#"{"query":"query{currentUser{username}}"}"#;
    let r = http()
        .send(Request { url: host().endpoint("api/graphql"), headers: vec![], json: Some(body) })
        .unwrap();
    assert_eq!(r.status, 200);
    assert!(r.body.contains("\"currentUser\":null"));
}

#[test]
#[ignore]
fn graphql_token_invalido_es_401() {
    let body = r#"{"query":"query{currentUser{username}}"}"#;
    let r = http()
        .send(Request {
            url: host().endpoint("api/graphql"),
            headers: vec![("private-token", "invalid-token-for-probe".into())],
            json: Some(body),
        })
        .unwrap();
    assert_eq!(r.status, 401);
    assert!(r.body.contains("Invalid token"));
}

#[test]
#[ignore]
fn fetch_sin_token_es_unauthorized() {
    let gl = GitLab::new(host(), Secret::new("invalid-token-for-probe".into()), http());
    assert!(matches!(gl.fetch(), Err(HttpError::Unauthorized)));
}

#[test]
#[ignore]
fn subruta_y_barra_final_en_host() {
    for raw in ["gitlab.com", "https://gitlab.com/", "https://gitlab.com"] {
        let h = Host::parse(raw).unwrap();
        assert_eq!(h.endpoint("api/graphql"), "https://gitlab.com/api/graphql");
        let body = r#"{"query":"query{currentUser{username}}"}"#;
        let r = http().send(Request { url: h.endpoint("api/graphql"), headers: vec![], json: Some(body) }).unwrap();
        assert_eq!(r.status, 200, "{raw}");
    }
}

#[test]
#[ignore]
fn self_hosted_publico_responde_graphql() {
    for base in ["https://invent.kde.org", "https://gitlab.gnome.org", "https://gitlab.freedesktop.org"] {
        let h = Host::parse(base).unwrap();
        let body = r#"{"query":"query{currentUser{username}}"}"#;
        let r = http().send(Request { url: h.endpoint("api/graphql"), headers: vec![], json: Some(body) }).unwrap();
        assert_eq!(r.status, 200, "{base}");
        assert!(r.body.contains("currentUser"), "{base} {}", r.body);
    }
}
