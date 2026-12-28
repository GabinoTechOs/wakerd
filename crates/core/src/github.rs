use crate::{
    forge::{graphql, Forge, Snapshot},
    host::Host,
    http::{HttpError, Request, Response, Secret, Transport},
    model::{sanitize, Ci, Item, Reason},
};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashSet},
    sync::{Arc, Mutex},
};

const QUERY: &str = "query{\
review:search(query:\"is:open is:pr archived:false review-requested:@me\",type:ISSUE,first:50){...R}\
mine:search(query:\"is:open is:pr archived:false author:@me\",type:ISSUE,first:50){...R}}\
fragment R on SearchResultItemConnection{pageInfo{hasNextPage}nodes{...on PullRequest{\
number title url updatedAt isDraft reviewDecision mergeStateStatus author{login}repository{nameWithOwner}headRefOid \
commits(last:1){nodes{commit{statusCheckRollup{state}}}}}}}";

pub struct GitHub {
    host: Host,
    token: Secret,
    http: Arc<dyn Transport>,
    /// Commits cuyo CI ya pasó, para no volver a preguntar.
    passed: Mutex<HashSet<String>>,
}

impl GitHub {
    pub fn new(token: Secret, http: Arc<dyn Transport>) -> Self {
        Self { host: Host::parse("github.com").expect("host constante"), token, http, passed: Mutex::default() }
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        vec![
            ("authorization", format!("Bearer {}", self.token.expose())),
            ("accept", "application/vnd.github+json".into()),
        ]
    }

    /// Los tokens fine-grained no tienen acceso a la API de Checks, así que en
    /// repos privados el resumen llega vacío. Se reconstruye desde Actions.
    fn ci_from_actions(&self, repo: &str, sha: &str) -> Ci {
        if !valid_repo(repo) || sha.is_empty() || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Ci::Unknown;
        }
        if self.passed.lock().is_ok_and(|p| p.contains(sha)) {
            return Ci::Passed;
        }
        let url = format!("https://api.github.com/repos/{repo}/actions/runs?head_sha={sha}&per_page=50");
        let ci = self
            .http
            .send(Request { url, headers: self.headers(), json: None })
            .and_then(Response::check)
            .map_or(Ci::Unknown, |r| runs_state(&r.body));
        if ci == Ci::Passed {
            if let Ok(mut p) = self.passed.lock() {
                if p.len() > 500 {
                    p.clear();
                }
                p.insert(sha.to_owned());
            }
        }
        ci
    }

    /// Solo para la prueba técnica: `/user` devuelve los scopes de un PAT clásico.
    pub fn whoami(&self) -> Result<Response, HttpError> {
        self.http
            .send(Request { url: "https://api.github.com/user".into(), headers: self.headers(), json: None })?
            .check()
    }

    /// Solo para la prueba técnica: sondeo condicional de notificaciones.
    pub fn notifications(&self, last_modified: Option<&str>) -> Result<Response, HttpError> {
        let mut headers = self.headers();
        if let Some(lm) = last_modified {
            headers.push(("if-modified-since", lm.to_owned()));
        }
        self.http
            .send(Request { url: "https://api.github.com/notifications?per_page=50".into(), headers, json: None })?
            .check()
    }
}

impl Forge for GitHub {
    fn host(&self) -> &Host {
        &self.host
    }

    fn fetch(&self) -> Result<Snapshot, HttpError> {
        let body = serde_json::json!({ "query": QUERY }).to_string();
        let res = self
            .http
            .send(Request { url: "https://api.github.com/graphql".into(), headers: self.headers(), json: Some(&body) })?
            .check()?;
        let mut raw = parse(&res.body)?;
        for pr in raw.prs.iter_mut().filter(|p| p.pr.ci == Ci::Unknown).take(MAX_FALLBACK) {
            pr.pr.ci = self.ci_from_actions(&pr.pr.repository.name_with_owner, &pr.pr.head_ref_oid);
        }
        Ok(raw.classify())
    }
}

/// Tope de consultas extra por sondeo: 20 por minuto quedan lejos del límite.
const MAX_FALLBACK: usize = 20;

fn valid_repo(r: &str) -> bool {
    r.split('/').count() == 2
        && r.split('/').all(|p| {
            !p.is_empty() && p != "." && p != ".." && p.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
}

#[derive(Deserialize)]
struct Runs {
    workflow_runs: Vec<Run>,
}
#[derive(Deserialize)]
struct Run {
    workflow_id: u64,
    run_number: u64,
    event: String,
    status: Option<String>,
    conclusion: Option<String>,
}

/// Resume las ejecuciones de un commit; de cada workflow cuenta la última.
fn runs_state(body: &str) -> Ci {
    let Ok(runs) = serde_json::from_str::<Runs>(body) else { return Ci::Unknown };
    let mut last: BTreeMap<(u64, String), Run> = BTreeMap::new();
    for r in runs.workflow_runs {
        let k = (r.workflow_id, r.event.clone());
        if last.get(&k).is_none_or(|p| p.run_number < r.run_number) {
            last.insert(k, r);
        }
    }
    let done = |r: &Run| r.status.as_deref() == Some("completed");
    let good = |r: &Run| matches!(r.conclusion.as_deref(), Some("success" | "skipped" | "neutral"));
    if last.is_empty() {
        Ci::Unknown
    } else if last.values().any(|r| done(r) && !good(r)) {
        Ci::Failed
    } else if last.values().all(done) {
        Ci::Passed
    } else {
        Ci::Pending
    }
}

#[derive(Deserialize)]
struct Data {
    review: Option<Conn>,
    mine: Option<Conn>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conn {
    page_info: PageInfo,
    nodes: Vec<Option<Pr>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pr {
    number: u64,
    title: String,
    url: String,
    updated_at: String,
    is_draft: bool,
    review_decision: Option<String>,
    merge_state_status: Option<String>,
    author: Option<Login>,
    repository: Repo,
    commits: Option<Commits>,
    head_ref_oid: String,
    #[serde(skip, default = "unknown")]
    ci: Ci,
}
fn unknown() -> Ci {
    Ci::Unknown
}
#[derive(Deserialize)]
struct Login {
    login: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Repo {
    name_with_owner: String,
}
#[derive(Deserialize)]
struct Commits {
    nodes: Vec<Option<CommitNode>>,
}
#[derive(Deserialize)]
struct CommitNode {
    commit: Commit,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Commit {
    status_check_rollup: Option<Rollup>,
}
#[derive(Deserialize)]
struct Rollup {
    state: String,
}

impl Pr {
    fn rollup(&self) -> Ci {
        let state = self
            .commits
            .as_ref()
            .and_then(|c| c.nodes.first()?.as_ref()?.commit.status_check_rollup.as_ref())
            .map(|r| r.state.as_str());
        match state {
            Some("SUCCESS") => Ci::Passed,
            Some("PENDING" | "EXPECTED") => Ci::Pending,
            Some("FAILURE" | "ERROR") => Ci::Failed,
            _ => Ci::Unknown,
        }
    }

    fn own_reason(&self) -> Option<Reason> {
        let decision = self.review_decision.as_deref();
        if decision == Some("CHANGES_REQUESTED") {
            return Some(Reason::ChangesRequested);
        }
        if self.ci == Ci::Failed {
            return Some(Reason::CiFailed);
        }
        let clean = !self.is_draft && self.merge_state_status.as_deref() == Some("CLEAN");
        let vouched = decision == Some("APPROVED") || (decision.is_none() && self.ci == Ci::Passed);
        (clean && vouched).then_some(Reason::ReadyToMerge)
    }

    fn into_item(self, reason: Reason) -> Item {
        Item {
            ci: self.ci,
            reason,
            repo: sanitize(&self.repository.name_with_owner, 140),
            number: self.number,
            title: sanitize(&self.title, 200),
            author: sanitize(self.author.as_ref().map_or("ghost", |a| &a.login), 60),
            updated_at: self.updated_at,
            key: self.url,
        }
    }
}

struct Found {
    pr: Pr,
    review: bool,
}
struct Raw {
    prs: Vec<Found>,
    complete: bool,
    warnings: Vec<String>,
}

impl Raw {
    fn classify(self) -> Snapshot {
        let items = self
            .prs
            .into_iter()
            .filter_map(|f| {
                let r = if f.review { Reason::ReviewRequested } else { f.pr.own_reason()? };
                Some(f.pr.into_item(r))
            })
            .collect();
        Snapshot { items, complete: self.complete, warnings: self.warnings }
    }
}

fn parse(body: &str) -> Result<Raw, HttpError> {
    // Los commits piden «Contents», que daría acceso al código, y su resumen de CI
    // pide Checks. Ambos son opcionales: el CI se reconstruye desde Actions.
    let (data, warnings) = graphql(body, "commits")?;
    let data: Data = serde_json::from_value(data).map_err(|e| HttpError::Body(e.to_string()))?;
    let mut out = Raw { complete: warnings.is_empty(), warnings, prs: vec![] };
    for (conn, review) in [(data.review, true), (data.mine, false)] {
        let Some(conn) = conn else {
            out.complete = false;
            continue;
        };
        out.complete &= !conn.page_info.has_next_page && conn.nodes.iter().all(Option::is_some);
        for mut pr in conn.nodes.into_iter().flatten() {
            pr.ci = pr.rollup();
            out.prs.push(Found { pr, review });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pr(n: u64, extra: &str, ci: &str) -> String {
        format!(
            r#"{{"number":{n},"title":"t","url":"https://github.com/a/b/pull/{n}","updatedAt":"x","isDraft":false,"headRefOid":"abc{n}",{extra},
            "author":null,"repository":{{"nameWithOwner":"a/b"}},"commits":{{"nodes":[{{"commit":{{"statusCheckRollup":{ci}}}}}]}}}}"#
        )
    }
    fn conn(n: &[String]) -> String {
        format!(r#"{{"pageInfo":{{"hasNextPage":false}},"nodes":[{}]}}"#, n.join(","))
    }

    #[test]
    fn clasifica_solo_lo_que_bloquea() {
        let ok = r#"{"state":"SUCCESS"}"#;
        let mine = [
            pr(1, r#""reviewDecision":"CHANGES_REQUESTED","mergeStateStatus":"BLOCKED""#, ok),
            pr(2, r#""reviewDecision":null,"mergeStateStatus":"UNSTABLE""#, r#"{"state":"FAILURE"}"#),
            pr(3, r#""reviewDecision":"APPROVED","mergeStateStatus":"CLEAN""#, "null"),
            pr(4, r#""reviewDecision":"REVIEW_REQUIRED","mergeStateStatus":"BLOCKED""#, ok),
            pr(5, r#""reviewDecision":null,"mergeStateStatus":"CLEAN""#, "null"),
        ];
        let review = [pr(9, r#""reviewDecision":null,"mergeStateStatus":"CLEAN""#, r#"{"state":"PENDING"}"#)];
        let s = parse(&format!(r#"{{"data":{{"review":{},"mine":{}}}}}"#, conn(&review), conn(&mine))).unwrap().classify();
        let got: Vec<_> = s.items.iter().map(|i| (i.number, i.reason)).collect();
        use Reason::*;
        assert_eq!(got, [(9, ReviewRequested), (1, ChangesRequested), (2, CiFailed), (3, ReadyToMerge)]);
        assert_eq!(s.items[0].ci, Ci::Pending);
        assert!(s.complete);
    }

    /// Simula un token fine-grained en un repo privado con Actions.
    struct Fake;
    impl Transport for Fake {
        fn send(&self, r: Request<'_>) -> Result<Response, HttpError> {
            let body = if r.url.ends_with("/graphql") {
                let e = r#""reviewDecision":"APPROVED","mergeStateStatus":"CLEAN""#;
                format!(
                    r#"{{"data":{{"review":{},"mine":{}}},"errors":[{{"message":"Resource not accessible by personal access token",
                    "path":["mine","nodes",0,"commits","nodes",0,"commit","statusCheckRollup"]}}]}}"#,
                    conn(&[pr(1, e, "null")]),
                    conn(&[pr(2, e, "null")])
                )
            } else {
                assert!(r.url.starts_with("https://api.github.com/repos/a/b/actions/runs?head_sha=abc"));
                let st = if r.url.contains("abc1") { r#""status":"in_progress","conclusion":null"# } else { r#""status":"completed","conclusion":"failure""# };
                format!(r#"{{"workflow_runs":[{{"workflow_id":1,"run_number":1,"event":"push",{st}}}]}}"#)
            };
            Ok(Response { status: 200, headers: vec![], body })
        }
    }

    #[test]
    fn ci_por_actions_si_no_hay_acceso_a_checks() {
        let s = GitHub::new(Secret::new("x".into()), Arc::new(Fake)).fetch().unwrap();
        assert!(s.complete && s.warnings.is_empty());
        let got: Vec<_> = s.items.iter().map(|i| (i.number, i.reason, i.ci)).collect();
        assert_eq!(got, [(1, Reason::ReviewRequested, Ci::Pending), (2, Reason::CiFailed, Ci::Failed)]);
    }

    #[test]
    fn cuenta_la_ultima_ejecucion_de_cada_workflow() {
        let run = |w, n, s, c| format!(r#"{{"workflow_id":{w},"run_number":{n},"event":"push","status":"{s}","conclusion":{c}}}"#);
        let st = |r: &[String]| runs_state(&format!(r#"{{"workflow_runs":[{}]}}"#, r.join(",")));
        assert_eq!(st(&[]), Ci::Unknown);
        assert_eq!(st(&[run(1, 1, "completed", r#""failure""#), run(1, 2, "completed", r#""success""#)]), Ci::Passed);
        assert_eq!(st(&[run(1, 1, "completed", r#""success""#), run(2, 1, "queued", "null")]), Ci::Pending);
        assert!(!valid_repo("a/../b") && !valid_repo("a/b?x") && valid_repo("a/b.c"));
    }

    /// Repo privado con un token sin «Contents»: GitHub anula el commit entero.
    #[test]
    fn sin_permiso_de_codigo_no_es_un_error() {
        let p = pr(7, r#""reviewDecision":"APPROVED","mergeStateStatus":"CLEAN""#, "null")
            .replace(r#"[{"commit":{"statusCheckRollup":null}}]"#, "[null]");
        assert!(p.contains(r#""nodes":[null]"#));
        let s = parse(&format!(
            r#"{{"data":{{"review":{},"mine":{}}},"errors":[{{"message":"Resource not accessible by personal access token",
            "path":["mine","nodes",0,"commits","nodes",0]}}]}}"#,
            conn(&[]),
            conn(&[p])
        ))
        .unwrap()
        .classify();
        assert!(s.complete && s.warnings.is_empty());
        assert_eq!((s.items[0].number, s.items[0].reason, s.items[0].ci), (7, Reason::ReadyToMerge, Ci::Unknown));
    }

    #[test]
    fn un_error_parcial_no_es_completo() {
        let s = parse(&format!(
            r#"{{"data":{{"review":{},"mine":null}},"errors":[{{"message":"Resource not accessible by personal access token"}}]}}"#,
            conn(&[])
        ))
        .unwrap();
        assert!(!s.complete);
        assert_eq!(s.warnings.len(), 1);
    }
}
