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
mod jobs;

use coach_core::{ai, db, insights, llm, settings, templates};
use serde::Deserialize;
use serde_json::json;

struct App {
    token: String,
    data_dir: PathBuf,
    db_path: PathBuf,
    log: Mutex<std::fs::File>,
    previews: ai::PreviewStore,
    jobs: jobs::Jobs,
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


fn json_code<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "invalid_request".into())
}

fn coach_fail(error: db::CoachError) -> axum::response::Response {
    let code = json_code(&error);
    let status = if code == "database_missing" {
        StatusCode::CONFLICT
    } else {
        StatusCode::INTERNAL_SERVER_ERROR
    };
    fail(&code, status)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RangeBody {
    days: u32,
    #[serde(default)]
    project: Option<String>,
    #[serde(default)]
    conversation: Option<String>,
}

async fn snapshot(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<RangeBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match db::snapshot(&app.db_path, body.days, body.project, body.conversation) {
        Ok(value) => Json(value).into_response(),
        Err(error) => coach_fail(error),
    }
}

async fn insights_handler(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<RangeBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match insights::insights(&app.db_path, body.days, body.project, body.conversation) {
        Ok(value) => Json(value).into_response(),
        Err(error) => coach_fail(error),
    }
}

async fn model_get(State(app): State<Shared>, headers: HeaderMap) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match llm::get_settings(&app.data_dir) {
        Ok(view) => Json(view).into_response(),
        Err(error) => fail(&json_code(&error), StatusCode::INTERNAL_SERVER_ERROR),
    }
}

async fn model_save(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<llm::ModelSettingsInput>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match llm::save_settings(&app.data_dir, &input) {
        Ok(view) => Json(view).into_response(),
        Err(error) => fail(&json_code(&error), StatusCode::BAD_REQUEST),
    }
}

async fn model_test(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(input): Json<llm::ModelSettingsInput>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match llm::test_settings(&app.data_dir, &input).await {
        Ok(report) => Json(report).into_response(),
        Err(error) => fail(&json_code(&error), StatusCode::BAD_GATEWAY),
    }
}

async fn ai_prepare(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(task): Json<ai::AiTask>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    let model = match llm::load_runtime(&app.data_dir) {
        Ok(model) => model,
        Err(error) => return fail(&json_code(&error), StatusCode::BAD_REQUEST),
    };
    match app.previews.prepare(&app.db_path, &model, task) {
        Ok(preview) => Json(preview).into_response(),
        Err(error) => fail(&json_code(&error), StatusCode::BAD_REQUEST),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendBody {
    preview_id: String,
    #[serde(default)]
    keep: Vec<String>,
}

async fn ai_send(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<SendBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    // Load the model before consuming the preview so a missing model never burns it.
    let model = match llm::load_runtime(&app.data_dir) {
        Ok(model) => model,
        Err(error) => return fail(&json_code(&error), StatusCode::BAD_REQUEST),
    };
    let pending = match app.previews.take(&model, &body.preview_id, &body.keep) {
        Ok(pending) => pending,
        Err(error) => return fail(&json_code(&error), StatusCode::BAD_REQUEST),
    };
    let job_id = jobs::new_id();
    if let Err(code) = app.jobs.insert(&job_id) {
        return fail(&code, StatusCode::INTERNAL_SERVER_ERROR);
    }
    let app_for_job = app.clone();
    let job_for_task = job_id.clone();
    let handle = tokio::spawn(async move {
        app_for_job.jobs.stage(&job_for_task, "requesting");
        let outcome = ai::send(pending).await;
        let mapped = outcome
            .map(|result| serde_json::to_value(result).unwrap_or(serde_json::Value::Null))
            .map_err(|error| json_code(&error));
        app_for_job.jobs.finish(&job_for_task, mapped);
    });
    app.jobs.attach(&job_id, handle.abort_handle());
    Json(json!({ "jobId": job_id })).into_response()
}

async fn ai_discard(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<IdBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    app.previews.discard(&body.id);
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JobBody {
    job_id: String,
}

async fn job_status(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<JobBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match app.jobs.status(&body.job_id) {
        Some(value) => Json(value).into_response(),
        None => fail("job_unknown", StatusCode::NOT_FOUND),
    }
}

async fn job_result(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<JobBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match app.jobs.result(&body.job_id) {
        Some(Ok(value)) => Json(value).into_response(),
        Some(Err(code)) => fail(&code, StatusCode::BAD_GATEWAY),
        None => fail("job_unknown", StatusCode::NOT_FOUND),
    }
}

async fn job_cancel(
    State(app): State<Shared>,
    headers: HeaderMap,
    Json(body): Json<JobBody>,
) -> impl IntoResponse {
    if !authorized(&app, &headers) {
        return fail("token_invalid", StatusCode::UNAUTHORIZED);
    }
    match app.jobs.cancel(&body.job_id) {
        jobs::CancelOutcome::Cancelled => Json(json!({ "ok": true })).into_response(),
        jobs::CancelOutcome::Finished => fail("job_finished", StatusCode::CONFLICT),
        jobs::CancelOutcome::Unknown => fail("job_unknown", StatusCode::NOT_FOUND),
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
    let db_path = arg(&args, "--db")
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
        db_path,
        log: Mutex::new(file),
        previews: ai::PreviewStore::default(),
        jobs: jobs::Jobs::default(),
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
        .route("/api/snapshot", post(snapshot))
        .route("/api/insights", post(insights_handler))
        .route("/api/model/get", post(model_get))
        .route("/api/model/save", post(model_save))
        .route("/api/model/test", post(model_test))
        .route("/api/ai/prepare", post(ai_prepare))
        .route("/api/ai/send", post(ai_send))
        .route("/api/ai/discard", post(ai_discard))
        .route("/api/jobs/status", post(job_status))
        .route("/api/jobs/result", post(job_result))
        .route("/api/jobs/cancel", post(job_cancel))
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
