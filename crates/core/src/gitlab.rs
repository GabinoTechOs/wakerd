use crate::{
    forge::{graphql, Forge, Snapshot},
    host::Host,
    http::{HttpError, Request, Response, Secret, Transport},
    model::{sanitize, Ci, Item, Reason},
};
use serde::Deserialize;
use std::sync::Arc;

/// Tope de páginas por conexión: 4 × 50 = 200 MR. Más allá se marca incompleto.
const MAX_PAGES: usize = 4;
const PAGE: usize = 50;

const FRAGMENT: &str = "fragment M on MergeRequestConnection{pageInfo{hasNextPage endCursor}nodes{\
iid title webUrl updatedAt draft detailedMergeStatus author{username}project{fullPath}headPipeline{status}\
approvedBy(first:1){nodes{username}}reviewers(first:50){nodes{username mergeRequestInteraction{reviewState}}}}}";

pub struct GitLab {
    host: Host,
    token: Secret,
    http: Arc<dyn Transport>,
}

impl GitLab {
    pub fn new(host: Host, token: Secret, http: Arc<dyn Transport>) -> Self {
        Self { host, token, http }
    }

    fn headers(&self) -> Vec<(&'static str, String)> {
        // GitLab acepta PRIVATE-TOKEN (recomendado para PAT) y Authorization: Bearer.
        // En gitlab.com ambos rechazan un token inválido con HTTP 401.
        vec![("private-token", self.token.expose().to_owned())]
    }

    fn post(&self, query: &str) -> Result<Response, HttpError> {
        let body = serde_json::json!({ "query": query }).to_string();
        self.http
            .send(Request { url: self.host.endpoint("api/graphql"), headers: self.headers(), json: Some(&body) })?
            .check()
    }

    /// Solo para la prueba técnica: scopes y caducidad del token.
    pub fn token_info(&self) -> Result<Response, HttpError> {
        self.http
            .send(Request {
                url: self.host.endpoint("api/v4/personal_access_tokens/self"),
                headers: self.headers(),
                json: None,
            })?
            .check()
    }
}

impl Forge for GitLab {
    fn host(&self) -> &Host {
        &self.host
    }

    fn fetch(&self) -> Result<Snapshot, HttpError> {
        let first = self.post(&query(None, None))?;
        let mut page = parse_page(&first.body, true)?;
        let mut items = std::mem::take(&mut page.items);
        let mut warnings = std::mem::take(&mut page.warnings);
        let mut complete = page.complete;
        let me = page.username.clone();

        for (field, mut conn) in [("reviewRequestedMergeRequests", page.review), ("authoredMergeRequests", page.mine)] {
            let mut pages = 1;
            while conn.has_next {
                if pages >= MAX_PAGES {
                    complete = false;
                    break;
                }
                let Some(cursor) = conn.end_cursor.take().filter(|c| cursor_ok(c)) else {
                    complete = false;
                    break;
                };
                let body = self.post(&query_one(field, Some(&cursor)))?.body;
                let next = parse_page(&body, false)?;
                if next.username != me {
                    return Err(HttpError::Unauthorized);
                }
                warnings.extend(next.warnings);
                complete &= next.complete;
                let more = if field.starts_with("review") { next.review } else { next.mine };
                items.extend(next.items);
                conn = more;
                pages += 1;
            }
            complete &= !conn.has_next;
        }
        Ok(Snapshot { items, complete: complete && warnings.is_empty(), warnings })
    }
}

fn query(review_after: Option<&str>, mine_after: Option<&str>) -> String {
    format!(
        "query{{currentUser{{username \
review:reviewRequestedMergeRequests(state:opened,first:{PAGE}{}){{...M}}\
mine:authoredMergeRequests(state:opened,first:{PAGE}{}){{...M}}}}}}{FRAGMENT}",
        after_arg(review_after),
        after_arg(mine_after)
    )
}

fn query_one(field: &str, after: Option<&str>) -> String {
    let alias = if field.starts_with("review") { "review" } else { "mine" };
    format!(
        "query{{currentUser{{username {alias}:{field}(state:opened,first:{PAGE}{}){{...M}}}}}}{FRAGMENT}",
        after_arg(after)
    )
}

fn after_arg(after: Option<&str>) -> String {
    match after {
        Some(c) if cursor_ok(c) => format!(",after:\"{c}\""),
        _ => String::new(),
    }
}

/// El cursor de GitLab es Base64 URL-safe. Cualquier otra cosa no se interpola.
fn cursor_ok(c: &str) -> bool {
    !c.is_empty() && c.len() <= 512 && c.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=_-".contains(&b))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    current_user: Option<Me>,
}
#[derive(Deserialize)]
struct Me {
    username: String,
    review: Option<Conn>,
    mine: Option<Conn>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Conn {
    page_info: PageInfo,
    nodes: Vec<Option<Mr>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageInfo {
    has_next_page: bool,
    #[serde(default)]
    end_cursor: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mr {
    iid: String,
    title: String,
    web_url: String,
    updated_at: String,
    draft: bool,
    detailed_merge_status: Option<String>,
    author: Option<User>,
    project: Project,
    head_pipeline: Option<Pipeline>,
    approved_by: Option<Users>,
    reviewers: Option<Users>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    full_path: String,
}
#[derive(Deserialize)]
struct Pipeline {
    status: String,
}
#[derive(Deserialize)]
struct Users {
    nodes: Vec<Option<User>>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct User {
    username: String,
    merge_request_interaction: Option<Interaction>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interaction {
    review_state: Option<String>,
}

impl Mr {
    fn ci(&self) -> Ci {
        match self.head_pipeline.as_ref().map(|p| p.status.as_str()) {
            Some("SUCCESS") => Ci::Passed,
            Some("FAILED") => Ci::Failed,
            Some(
                "CREATED" | "WAITING_FOR_RESOURCE" | "WAITING_FOR_CALLBACK" | "PREPARING" | "PENDING" | "RUNNING"
                | "SCHEDULED" | "CANCELING",
            ) => Ci::Pending,
            _ => Ci::Unknown,
        }
    }

    /// GitLab sigue listando los MR que ya revisaste; esos no te bloquean.
    /// El enum GraphQL `MergeRequestReviewState` incluye UNREVIEWED, REVIEW_STARTED,
    /// REVIEWED, APPROVED, REQUESTED_CHANGES y UNAPPROVED. En gitlab.com, sin token,
    /// un MR público devolvió `REQUESTED_CHANGES`.
    fn awaits(&self, me: &str) -> bool {
        let state = self
            .reviewers
            .iter()
            .flat_map(|r| r.nodes.iter().flatten())
            .find(|u| u.username == me)
            .and_then(|u| u.merge_request_interaction.as_ref()?.review_state.as_deref());
        matches!(state, None | Some("UNREVIEWED" | "REVIEW_STARTED" | "UNAPPROVED"))
    }

    fn own_reason(&self) -> Option<Reason> {
        let status = self.detailed_merge_status.as_deref();
        if status == Some("REQUESTED_CHANGES") {
            return Some(Reason::ChangesRequested);
        }
        if self.ci() == Ci::Failed {
            return Some(Reason::CiFailed);
        }
        let approved = self.approved_by.as_ref().is_some_and(|a| !a.nodes.is_empty());
        (!self.draft && status == Some("MERGEABLE") && (approved || self.ci() == Ci::Passed))
            .then_some(Reason::ReadyToMerge)
    }

}

struct ConnState {
    has_next: bool,
    end_cursor: Option<String>,
}

struct Page {
    username: String,
    items: Vec<Item>,
    warnings: Vec<String>,
    complete: bool,
    review: ConnState,
    mine: ConnState,
}

fn conn_state(conn: &Option<Conn>) -> ConnState {
    match conn {
        Some(c) => ConnState { has_next: c.page_info.has_next_page, end_cursor: c.page_info.end_cursor.clone() },
        None => ConnState { has_next: false, end_cursor: None },
    }
}

fn parse_page(body: &str, require_both: bool) -> Result<Page, HttpError> {
    let (data, warnings) = graphql(body, "")?;
    let data: Data = serde_json::from_value(data).map_err(|e| HttpError::Body(e.to_string()))?;
    // GitLab responde 200 con `currentUser: null` si no hay token o no es válido
    // cuando la petición no lleva cabecera. Con cabecera inválida responde 401.
    let me = data.current_user.ok_or(HttpError::Unauthorized)?;
    let mut items = vec![];
    let mut complete = warnings.is_empty();
    for (conn, review) in [(&me.review, true), (&me.mine, false)] {
        let Some(conn) = conn else {
            if require_both {
                complete = false;
            }
            continue;
        };
        complete &= conn.nodes.iter().all(Option::is_some);
        for mr in conn.nodes.iter().flatten() {
            let reason = if review { mr.awaits(&me.username).then_some(Reason::ReviewRequested) } else { mr.own_reason() };
            if let Some(r) = reason {
                items.push(mr.clone_item(r));
            }
        }
    }
    Ok(Page {
        username: me.username,
        items,
        complete,
        warnings,
        review: conn_state(&me.review),
        mine: conn_state(&me.mine),
    })
}

impl Mr {
    fn clone_item(&self, reason: Reason) -> Item {
        Item {
            ci: self.ci(),
            reason,
            repo: sanitize(&self.project.full_path, 140),
            number: self.iid.parse().unwrap_or(0),
            title: sanitize(&self.title, 200),
            author: sanitize(self.author.as_ref().map_or("ghost", |a| &a.username), 60),
            updated_at: self.updated_at.clone(),
            key: self.web_url.clone(),
        }
    }
}

#[cfg(test)]
fn parse(body: &str) -> Result<Snapshot, HttpError> {
    let page = parse_page(body, true)?;
    let complete = page.complete && !page.review.has_next && !page.mine.has_next;
    Ok(Snapshot { items: page.items, complete, warnings: page.warnings })
}

/// Codifica `grupo/subgrupo/proyecto` como exige la REST API (`%2F`).
pub fn encode_project_path(path: &str) -> String {
    path.split('/').map(encode_segment).collect::<Vec<_>>().join("%2F")
}

fn encode_segment(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Transport;
    use std::sync::Mutex;

    fn mr(iid: u32, status: &str, ci: &str, my_state: &str) -> String {
        format!(
            r#"{{"iid":"{iid}","title":"t","webUrl":"https://gitlab.com/a/b/-/merge_requests/{iid}","updatedAt":"x","draft":false,
            "detailedMergeStatus":"{status}","author":{{"username":"ana"}},"project":{{"fullPath":"a/b"}},"headPipeline":{ci},
            "approvedBy":{{"nodes":[]}},"reviewers":{{"nodes":[{{"username":"yo","mergeRequestInteraction":{{"reviewState":"{my_state}"}}}}]}}}}"#
        )
    }

    #[test]
    fn clasifica_solo_lo_que_bloquea() {
        let ok = r#"{"status":"SUCCESS"}"#;
        let body = format!(
            r#"{{"data":{{"currentUser":{{"username":"yo",
            "review":{{"pageInfo":{{"hasNextPage":false}},"nodes":[{},{}]}},
            "mine":{{"pageInfo":{{"hasNextPage":true}},"nodes":[{},{},{},{}]}}}}}}}}"#,
            mr(1, "NOT_APPROVED", r#"{"status":"RUNNING"}"#, "UNREVIEWED"),
            mr(2, "MERGEABLE", ok, "APPROVED"),
            mr(3, "REQUESTED_CHANGES", ok, "x"),
            mr(4, "CI_MUST_PASS", r#"{"status":"FAILED"}"#, "x"),
            mr(5, "MERGEABLE", ok, "x"),
            mr(6, "MERGEABLE", "null", "x"),
        );
        let s = parse(&body).unwrap();
        let got: Vec<_> = s.items.iter().map(|i| (i.number, i.reason)).collect();
        use Reason::*;
        assert_eq!(got, [(1, ReviewRequested), (3, ChangesRequested), (4, CiFailed), (5, ReadyToMerge)]);
        assert!(!s.complete, "hay más páginas");
    }

    #[test]
    fn usuario_nulo_es_token_invalido() {
        assert!(matches!(
            parse(include_str!("../tests/fixtures/gitlab/unauth_current_user.json")),
            Err(HttpError::Unauthorized)
        ));
    }

    #[test]
    fn mr_publico_real_requested_changes() {
        let mr: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/public_mr_287407.json")).unwrap();
        let node = &mr["data"]["project"]["mergeRequest"];
        let body = format!(
            r#"{{"data":{{"currentUser":{{"username":"oyakovenko-ext","review":{{"pageInfo":{{"hasNextPage":false}},"nodes":[]}},
            "mine":{{"pageInfo":{{"hasNextPage":false}},"nodes":[{node}]}}}}}}}}"#
        );
        let s = parse(&body).unwrap();
        assert_eq!(s.items.len(), 1);
        assert_eq!(s.items[0].number, 287407);
        assert_eq!(s.items[0].reason, Reason::ChangesRequested);
        assert_eq!(s.items[0].ci, Ci::Pending);
        assert_eq!(s.items[0].repo, "gitlab-org/gitlab");
        assert!(s.items[0].key.contains("/-/merge_requests/287407"));
    }

    #[test]
    fn mr_publico_real_failed_pipeline_no_es_mergeable() {
        let mr: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/public_mr_287408.json")).unwrap();
        let node = &mr["data"]["project"]["mergeRequest"];
        assert_eq!(node["iid"], "287408", "GraphQL serializa iid como string");
        assert_eq!(node["detailedMergeStatus"], "NOT_APPROVED");
        assert_eq!(node["headPipeline"]["status"], "FAILED");
        let body = format!(
            r#"{{"data":{{"currentUser":{{"username":"imrishabh18","review":{{"pageInfo":{{"hasNextPage":false}},"nodes":[]}},
            "mine":{{"pageInfo":{{"hasNextPage":false}},"nodes":[{node}]}}}}}}}}"#
        );
        let s = parse(&body).unwrap();
        assert_eq!(s.items[0].reason, Reason::CiFailed);
        assert_eq!(s.items[0].ci, Ci::Failed);
    }

    #[test]
    fn rest_iid_es_entero_y_el_estado_va_en_minusculas() {
        let list: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/rest_mrs_opened.json")).unwrap();
        let mr = &list[0];
        assert!(mr["iid"].is_number(), "REST serializa iid como entero");
        assert_eq!(mr["detailed_merge_status"], "not_approved");
        assert!(mr.get("head_pipeline").is_none(), "la lista REST no incluye head_pipeline");
        assert!(mr["web_url"].as_str().unwrap().contains("/-/merge_requests/"));
    }

    #[test]
    fn paginacion_graphql_publica_trae_cursor() {
        let v: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/graphql_page1.json")).unwrap();
        let info = &v["data"]["project"]["mergeRequests"]["pageInfo"];
        assert_eq!(info["hasNextPage"], true);
        let cursor = info["endCursor"].as_str().unwrap();
        assert!(cursor_ok(cursor), "{cursor}");
        let page2: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/gitlab/graphql_page2.json")).unwrap();
        let a = v["data"]["project"]["mergeRequests"]["nodes"][0]["iid"].as_str().unwrap();
        let b = page2["data"]["project"]["mergeRequests"]["nodes"][0]["iid"].as_str().unwrap();
        assert_ne!(a, b);
    }

    #[test]
    fn errores_rest_capturados() {
        assert_eq!(
            include_str!("../tests/fixtures/gitlab/rest_401.json").trim(),
            r#"{"message":"401 Unauthorized"}"#
        );
        assert_eq!(
            include_str!("../tests/fixtures/gitlab/rest_404_missing.json").trim(),
            r#"{"message":"404 Project Not Found"}"#
        );
        assert_eq!(
            include_str!("../tests/fixtures/gitlab/rest_404_unencoded.json").trim(),
            r#"{"error":"404 Not Found"}"#
        );
        assert_eq!(
            include_str!("../tests/fixtures/gitlab/graphql_invalid_token.json").trim(),
            r#"{"errors":[{"message":"Invalid token"}]}"#
        );
    }

    #[test]
    fn encode_project_path_coincide_con_gitlab() {
        assert_eq!(encode_project_path("gitlab-org/gitlab"), "gitlab-org%2Fgitlab");
        assert_eq!(
            encode_project_path("gitlab-org/quality/engineering-productivity/team"),
            "gitlab-org%2Fquality%2Fengineering-productivity%2Fteam"
        );
    }

    #[test]
    fn consulta_usa_graphql_y_private_token() {
        struct Capture(Mutex<Vec<Request<'static>>>);
        impl Transport for Capture {
            fn send(&self, req: Request<'_>) -> Result<Response, HttpError> {
                self.0.lock().unwrap().push(Request {
                    url: req.url,
                    headers: req.headers,
                    json: None,
                });
                Ok(Response {
                    status: 200,
                    headers: vec![],
                    body: r#"{"data":{"currentUser":{"username":"yo","review":{"pageInfo":{"hasNextPage":false},"nodes":[]},"mine":{"pageInfo":{"hasNextPage":false},"nodes":[]}}}}"#.into(),
                })
            }
        }
        let cap = Arc::new(Capture(Mutex::new(vec![])));
        let host = Host::parse("https://gitlab.example.com/gitlab/").unwrap();
        let s = GitLab::new(host, Secret::new("tok".into()), cap.clone()).fetch().unwrap();
        assert!(s.items.is_empty() && s.complete);
        let reqs = cap.0.lock().unwrap();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].url, "https://gitlab.example.com/gitlab/api/graphql");
        assert!(reqs[0].headers.iter().any(|(k, v)| *k == "private-token" && v == "tok"));
        assert!(!reqs[0].headers.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization")));
    }

    #[test]
    fn pagina_con_cursor_real() {
        struct Pages(Mutex<u8>);
        impl Transport for Pages {
            fn send(&self, req: Request<'_>) -> Result<Response, HttpError> {
                let n = {
                    let mut g = self.0.lock().unwrap();
                    *g += 1;
                    *g
                };
                let body = if n == 1 {
                    r#"{"data":{"currentUser":{"username":"yo",
                    "review":{"pageInfo":{"hasNextPage":true,"endCursor":"Y3Vyc29yMQ=="},"nodes":[]},
                    "mine":{"pageInfo":{"hasNextPage":false},"nodes":[]}}}}"#
                } else {
                    let q = req.json.unwrap_or("");
                    assert!(q.contains("after:") && q.contains("Y3Vyc29yMQ=="), "{q}");
                    r#"{"data":{"currentUser":{"username":"yo",
                    "review":{"pageInfo":{"hasNextPage":false,"endCursor":null},"nodes":[]}}}}"#
                };
                Ok(Response { status: 200, headers: vec![], body: body.into() })
            }
        }
        let s = GitLab::new(Host::parse("gitlab.com").unwrap(), Secret::new("tok".into()), Arc::new(Pages(Mutex::new(0))))
            .fetch()
            .unwrap();
        assert!(s.complete);
    }

    #[test]
    fn un_cursor_raro_no_repite_la_primera_pagina() {
        struct Raro(Mutex<u8>);
        impl Transport for Raro {
            fn send(&self, _: Request<'_>) -> Result<Response, HttpError> {
                *self.0.lock().unwrap() += 1;
                let body = r#"{"data":{"currentUser":{"username":"yo",
                "review":{"pageInfo":{"hasNextPage":true,"endCursor":"a\"b"},"nodes":[]},
                "mine":{"pageInfo":{"hasNextPage":false},"nodes":[]}}}}"#;
                Ok(Response { status: 200, headers: vec![], body: body.into() })
            }
        }
        let t = Arc::new(Raro(Mutex::new(0)));
        let s = GitLab::new(Host::parse("gitlab.com").unwrap(), Secret::new("tok".into()), t.clone()).fetch().unwrap();
        assert!(!s.complete);
        assert_eq!(*t.0.lock().unwrap(), 1);
    }

    #[test]
    fn reviewed_y_requested_changes_ya_no_esperan_revision() {
        let body = format!(
            r#"{{"data":{{"currentUser":{{"username":"yo",
            "review":{{"pageInfo":{{"hasNextPage":false}},"nodes":[{},{}]}},
            "mine":{{"pageInfo":{{"hasNextPage":false}},"nodes":[]}}}}}}}}"#,
            mr(1, "NOT_APPROVED", "null", "REVIEWED"),
            mr(2, "REQUESTED_CHANGES", "null", "REQUESTED_CHANGES"),
        );
        assert!(parse(&body).unwrap().items.is_empty());
    }
}
