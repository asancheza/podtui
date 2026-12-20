use crate::backend::{Job, Output, Podman, validate_create};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State, rejection::JsonRejection},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::Semaphore;

const HOST: &str = "127.0.0.1:8787";
const ORIGIN: &str = "http://127.0.0.1:8787";

struct Server {
    podman: Podman,
    token: String,
    slot: Semaphore,
}

type Shared = Arc<Server>;
type ApiResult = Result<Json<Value>, ApiError>;

struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "error": self.1 }))).into_response()
    }
}

fn bad_request(message: impl Into<String>) -> ApiError {
    ApiError(StatusCode::BAD_REQUEST, message.into())
}

fn router(podman: Podman) -> Router {
    let state = Arc::new(Server {
        podman,
        token: uuid::Uuid::new_v4().to_string(),
        slot: Semaphore::new(1),
    });
    Router::new()
        .route("/", get(index))
        .route(
            "/app.css",
            get(|| async { asset("text/css", include_str!("../web/app.css")) }),
        )
        .route(
            "/app.js",
            get(|| async { asset("text/javascript", include_str!("../web/app.js")) }),
        )
        .route(
            "/site/",
            get(|| async { Html(include_str!("../docs/index.html")) }),
        )
        .route(
            "/site/styles.css",
            get(|| async { asset("text/css", include_str!("../docs/styles.css")) }),
        )
        .route(
            "/site/site.js",
            get(|| async { asset("text/javascript", include_str!("../docs/site.js")) }),
        )
        .route("/api/containers", get(list).post(create))
        .route("/api/containers/{id}/{action}", get(detail).post(action))
        .layer(DefaultBodyLimit::max(16 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

fn asset(content_type: &'static str, body: &'static str) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, content_type)], body)
}

async fn index(State(state): State<Shared>) -> Html<String> {
    Html(include_str!("../web/index.html").replace("__PODTUI_TOKEN__", &state.token))
}

async fn guard(State(state): State<Shared>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let is_api = request.uri().path().starts_with("/api/");
    let valid_host = headers.get(header::HOST).and_then(|v| v.to_str().ok()) == Some(HOST);
    let valid_origin = !is_api
        || headers
            .get(header::ORIGIN)
            .is_none_or(|v| v.to_str().ok() == Some(ORIGIN));
    let valid_site = !is_api
        || headers
            .get("sec-fetch-site")
            .is_none_or(|v| v == "same-origin" || v == "none");
    let valid_token = !is_api
        || headers.get("x-podtui-token").and_then(|v| v.to_str().ok()) == Some(&state.token);
    if !valid_host || !valid_origin || !valid_site || !valid_token {
        return ApiError(
            StatusCode::FORBIDDEN,
            "Only the local Podtui interface can access this server".into(),
        )
        .into_response();
    }
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(
        "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
    ));
    response
}

async fn execute(state: &Server, job: Job) -> ApiResult {
    let _permit = state.slot.try_acquire().map_err(|_| {
        ApiError(
            StatusCode::CONFLICT,
            "Another Podman operation is running. Wait, then refresh.".into(),
        )
    })?;
    let output = state.podman.execute(&job).await.map_err(|error| {
        eprintln!("Podman web operation failed: {error:#}");
        ApiError(StatusCode::BAD_GATEWAY, format!("{error:#}"))
    })?;
    Ok(Json(match output {
        Output::Containers(containers) => json!({ "containers": containers }),
        Output::Detail(text) => json!({ "text": text }),
        Output::Changed(message) => json!({ "message": message }),
    }))
}

async fn list(State(state): State<Shared>) -> ApiResult {
    execute(&state, Job::List).await
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Create {
    image: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    port: String,
}

async fn create(
    State(state): State<Shared>,
    input: Result<Json<Create>, JsonRejection>,
) -> ApiResult {
    let Json(input) = input.map_err(|error| bad_request(error.body_text()))?;
    let image = input.image.trim().to_string();
    let name = input.name.trim().to_string();
    let port = input.port.trim().to_string();
    validate_create(&image, &name, &port).map_err(|error| bad_request(error.to_string()))?;
    execute(&state, Job::Create { image, name, port }).await
}

fn validate_id(id: &str) -> Result<(), ApiError> {
    if id.is_empty()
        || id.len() > 128
        || id.starts_with('-')
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c))
    {
        return Err(bad_request("Invalid container identifier"));
    }
    Ok(())
}

async fn detail(
    State(state): State<Shared>,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult {
    validate_id(&id)?;
    let job = match action.as_str() {
        "logs" => Job::Logs(id),
        "inspect" => Job::Inspect(id),
        _ => return Err(bad_request("Unknown read operation")),
    };
    execute(&state, job).await
}

async fn action(
    State(state): State<Shared>,
    Path((id, action)): Path<(String, String)>,
) -> ApiResult {
    validate_id(&id)?;
    let job = match action.as_str() {
        "start" => Job::Start(id),
        "stop" => Job::Stop(id),
        "restart" => Job::Restart(id),
        "remove" => Job::Remove(id),
        _ => return Err(bad_request("Unknown container action")),
    };
    execute(&state, job).await
}

pub async fn serve() -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind(HOST).await?;
    println!("Podtui web: {ORIGIN}\nLanding preview: {ORIGIN}/site/\nCtrl+C to stop.");
    axum::serve(listener, router(Podman::default()))
        .with_graceful_shutdown(async {
            if let Err(error) = tokio::signal::ctrl_c().await {
                eprintln!("Could not listen for shutdown: {error}");
            }
        })
        .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::{Body, to_bytes},
        http::Request,
    };
    use std::os::unix::fs::PermissionsExt;
    use tower::ServiceExt;

    async fn token(router: &Router) -> String {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header("host", HOST)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let html = String::from_utf8(
            to_bytes(response.into_body(), 1024 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        html.split("name=\"podtui-token\" content=\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string()
    }

    #[tokio::test]
    async fn blocks_foreign_origins_hosts_and_missing_tokens() {
        let app = router(Podman::default());
        let token = token(&app).await;
        for (host, origin, supplied_token, site) in [
            ("attacker.test:8787", ORIGIN, token.as_str(), "same-origin"),
            (HOST, "https://attacker.test", token.as_str(), "same-origin"),
            (HOST, ORIGIN, "", "same-origin"),
            (HOST, ORIGIN, token.as_str(), "cross-site"),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/containers")
                        .header("host", host)
                        .header("origin", origin)
                        .header("x-podtui-token", supplied_token)
                        .header("sec-fetch-site", site)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
        }
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/")
                    .header("host", HOST)
                    .header("sec-fetch-site", "cross-site")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn serves_assets_and_reports_runtime_failure() {
        let app = router(Podman::with_executable("/nonexistent/podtui-test".into()));
        let token = token(&app).await;
        for path in [
            "/",
            "/app.css",
            "/app.js",
            "/site/",
            "/site/styles.css",
            "/site/site.js",
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(path)
                        .header("host", HOST)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert!(
                response
                    .headers()
                    .contains_key(header::CONTENT_SECURITY_POLICY)
            );
        }
        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/containers")
                    .header("host", HOST)
                    .header("x-podtui-token", token)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY);
        let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("Could not start Podman"));
    }

    #[tokio::test]
    async fn api_lists_and_dispatches_guarded_actions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("podman");
        std::fs::write(&path, r#"#!/bin/sh
case "$*" in
  'ps --all --format json') printf '[{"Id":"abc","Names":["web"],"Image":"nginx","State":"running"}]' ;;
  'stop -- abc') printf abc ;;
  *) echo 'unexpected arguments' >&2; exit 2 ;;
esac
"#).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
        let app = router(Podman::with_executable(path.into_os_string()));
        let token = token(&app).await;
        for (method, uri, body, expected) in [
            ("GET", "/api/containers", "", StatusCode::OK),
            ("POST", "/api/containers/abc/stop", "", StatusCode::OK),
            (
                "POST",
                "/api/containers/abc/exec",
                "",
                StatusCode::BAD_REQUEST,
            ),
            (
                "POST",
                "/api/containers",
                r#"{"image":"nginx","port":"0:80"}"#,
                StatusCode::BAD_REQUEST,
            ),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(uri)
                        .header("host", HOST)
                        .header("origin", ORIGIN)
                        .header("x-podtui-token", &token)
                        .header("content-type", "application/json")
                        .body(Body::from(body))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected);
            if uri == "/api/containers" && method == "GET" {
                let value: Value =
                    serde_json::from_slice(&to_bytes(response.into_body(), 1024).await.unwrap())
                        .unwrap();
                assert_eq!(value["containers"][0]["Id"], "abc");
            }
        }
    }
}
