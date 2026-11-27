use std::{
    fs::OpenOptions,
    io::{BufRead, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use coach_core::{settings, templates};
use serde::Deserialize;
use serde_json::json;

struct App {
    token: String,
    data_dir: PathBuf,
    log: Mutex<std::fs::File>,
}

type Shared = Arc<App>;

fn now_ms() -> i64 {
    chrono_now()
}

fn chrono_now() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|value| value.as_millis() as i64)
        .unwrap_or_default()
}

fn log(app: &App, message: &str) {
    if let Ok(mut file) = app.log.lock() {
        let _ = writeln!(
            file,
            "{} {}",
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
            message
        );
    }
}

fn fail(code: &str, status: StatusCode) -> axum::response::Response {
    (status, Json(json!({ "error": code }))).into_response()
}

fn authorized(app: &App, headers: &HeaderMap) -> bool {
    headers
        .get("X-Token")
        .and_then(|value| value.to_str().ok())
        .map(|value| value == app.token)
        .unwrap_or(false)
}

async fn health(State(app): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
struct IdBody {
    id: String,
}

async fn templates_list(State(app): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match templates::list(&app.data_dir) {
        Ok(list) => Json(json!({ "templates": list })).into_response(),
        Err(code) => fail(&code, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn templates_save(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<templates::TemplateInput>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match templates::save(&app.data_dir, input, now_ms()) {
        Ok(template) => Json(json!({ "template": template })).into_response(),
        Err(code) => fail(&code, StatusCode::BAD_REQUEST),
    }
}

async fn templates_delete(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<IdBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match templates::delete(&app.data_dir, &body.id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(code) => fail(&code, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn templates_use(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<IdBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match templates::mark_used(&app.data_dir, &body.id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(code) => fail(&code, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn templates_export(State(app): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match templates::export(&app.data_dir) {
        Ok(markdown) => Json(json!({ "markdown": markdown })).into_response(),
        Err(code) => fail(&code, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

#[derive(Deserialize)]
struct ImportBody {
    content: String,
}

async fn templates_import(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<ImportBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match templates::import(&app.data_dir, &body.content, now_ms()) {
        Ok(added) => Json(json!({ "added": added })).into_response(),
        Err(code) => fail(&code, StatusCode::BAD_REQUEST),
    }
}

async fn settings_get(State(app): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match settings::load(&app.data_dir) {
        Ok(value) => Json(value).into_response(),
        Err(code) => fail(&code, StatusCode::CONFLICT),
    }
}

async fn settings_set(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(value): Json<settings::Settings>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match settings::save(&app.data_dir, value) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(code) => fail(&code, StatusCode::INTERNAL_SERVER_ERROR),
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|value| value == name)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn read_token() -> String {
    let mut line = String::new();
    let _ = std::io::stdin().lock().read_line(&mut line);
    line.trim().to_owned()
}

fn watch_stdin() {
    std::thread::spawn(|| {
        let stdin = std::io::stdin();
        let mut line = String::new();
        loop {
            line.clear();
            if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            if line.trim() == "shutdown" {
                std::process::exit(0);
            }
        }
    });
}

#[tokio::main]
async fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().collect();
    let port: u16 = arg(&args, "--port")
        .ok_or("missing --port")?
        .parse()
        .map_err(|_| "invalid --port")?;
    let data_dir = PathBuf::from(arg(&args, "--data-dir").ok_or("missing --data-dir")?);
    let log_file = PathBuf::from(arg(&args, "--log-file").ok_or("missing --log-file")?);
    let _db = arg(&args, "--db")
        .map(PathBuf::from)
        .unwrap_or_else(default_db_path);
    std::fs::create_dir_all(&data_dir).map_err(|error| error.to_string())?;
    if let Some(parent) = log_file.parent() {
        std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_file)
        .map_err(|error| error.to_string())?;

    let token = read_token();
    if token.is_empty() {
        return Err("missing token on stdin".into());
    }
    watch_stdin();

    let app = Arc::new(App {
        token,
        data_dir,
        log: Mutex::new(file),
    });

    let router = Router::new()
        .route("/health", get(health))
        .route("/api/templates/list", post(templates_list))
        .route("/api/templates/save", post(templates_save))
        .route("/api/templates/delete", post(templates_delete))
        .route("/api/templates/use", post(templates_use))
        .route("/api/templates/export", post(templates_export))
        .route("/api/templates/import", post(templates_import))
        .route("/api/settings/get", post(settings_get))
        .route("/api/settings/set", post(settings_set))
        .with_state(app.clone());

    log(&app, &format!("listening on 127.0.0.1:{port}"));
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|error| error.to_string())?;
    axum::serve(listener, router)
        .await
        .map_err(|error| error.to_string())
}

fn default_db_path() -> PathBuf {
    match std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")) {
        Some(home) => Path::new(&home).join(".zcode").join("cli").join("db").join("db.sqlite"),
        None => PathBuf::from("db.sqlite"),
    }
}
