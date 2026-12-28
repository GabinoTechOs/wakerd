use crate::{
    forge::{graphql, Forge, Snapshot},
    host::Host,
    http::{HttpError, Request, Response, Secret, Transport},
    model::{sanitize, Ci, Item, Reason},
};
use serde::Deserialize;
use std::sync::Arc;

const QUERY: &str = "query{currentUser{username \
review:reviewRequestedMergeRequests(state:opened,first:50){...M}\
mine:authoredMergeRequests(state:opened,first:50){...M}}}\
fragment M on MergeRequestConnection{pageInfo{hasNextPage}nodes{\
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
        vec![("private-token", self.token.expose().to_owned())]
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
        let body = serde_json::json!({ "query": QUERY }).to_string();
        let res = self
            .http
            .send(Request { url: self.host.endpoint("api/graphql"), headers: self.headers(), json: Some(&body) })?
            .check()?;
        parse(&res.body)
    }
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
            Some("CREATED" | "WAITING_FOR_RESOURCE" | "WAITING_FOR_CALLBACK" | "PREPARING" | "PENDING" | "RUNNING" | "SCHEDULED") => {
                Ci::Pending
            }
            _ => Ci::Unknown,
        }
    }

    /// GitLab sigue listando los MR que ya revisaste; esos no te bloquean.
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

    fn into_item(self, reason: Reason) -> Item {
        Item {
            ci: self.ci(),
            reason,
            repo: sanitize(&self.project.full_path, 140),
            number: self.iid.parse().unwrap_or(0),
            title: sanitize(&self.title, 200),
            author: sanitize(self.author.as_ref().map_or("ghost", |a| &a.username), 60),
            updated_at: self.updated_at,
            key: self.web_url,
        }
    }
}

fn parse(body: &str) -> Result<Snapshot, HttpError> {
    let (data, warnings) = graphql(body, "")?;
    let data: Data = serde_json::from_value(data).map_err(|e| HttpError::Body(e.to_string()))?;
    // GitLab responde 200 con `currentUser: null` si el token no es válido.
    let me = data.current_user.ok_or(HttpError::Unauthorized)?;
    let mut out = Snapshot { complete: warnings.is_empty(), warnings, items: vec![] };
    for (conn, review) in [(me.review, true), (me.mine, false)] {
        let Some(conn) = conn else {
            out.complete = false;
            continue;
        };
        out.complete &= !conn.page_info.has_next_page && conn.nodes.iter().all(Option::is_some);
        for mr in conn.nodes.into_iter().flatten() {
            let reason = if review { mr.awaits(&me.username).then_some(Reason::ReviewRequested) } else { mr.own_reason() };
            if let Some(r) = reason {
                out.items.push(mr.into_item(r));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        assert!(matches!(parse(r#"{"data":{"currentUser":null}}"#), Err(HttpError::Unauthorized)));
    }
}
