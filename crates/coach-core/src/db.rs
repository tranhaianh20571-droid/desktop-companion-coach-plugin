use std::{
    collections::BTreeMap,
    env, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};

use chrono::{DateTime, Days, Local, NaiveDate, TimeDelta, TimeZone, Utc};
use rusqlite::{params, Connection, ErrorCode, OpenFlags};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachSnapshot {
    pub days: u32,
    pub project: Option<String>,
    pub daily: Vec<CoachDay>,
    pub active_days: u32,
    pub total_sessions: u64,
    pub projects: Vec<CoachProject>,
    pub conversations: Vec<CoachConversation>,
    pub conversation: Option<String>,
    pub tools: Vec<CoachTool>,
    pub total_tool_calls: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachDay {
    pub date: String,
    pub sessions: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachProject {
    pub id: String,
    pub name: String,
    pub session_count: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachConversation {
    pub id: String,
    pub title: String,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct CoachTool {
    pub name: String,
    pub count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CoachError {
    ForbiddenWindow,
    InvalidDays,
    InvalidProject,
    InvalidConversation,
    DatabaseMissing,
    DatabaseIncompatible,
    DatabaseBusy,
    DatabaseError,
}

const TOOL_LIMIT: u32 = 20;

// These are the session types shown as user tasks by ZCode, minus workflow parents.
// A user fork retains its source as parent_id. Task links identify worker children.
const ELIGIBLE_SESSIONS: &str = "
    s.task_type IN ('interactive', 'fork')
    AND (s.parent_id IS NULL OR s.task_type = 'fork')
    AND s.time_deleted IS NULL
    AND s.time_created BETWEEN ?1 AND ?2
    AND NOT EXISTS (
        SELECT 1 FROM session_task_link AS l WHERE l.child_session_id = s.id
    )";

/// Read a snapshot from an explicit database path. The sidecar resolves the
/// path from `--db`, `ZCODE_STORAGE_DIR`, or the default ZCode location.
pub fn snapshot(
    db_path: &Path,
    days: u32,
    project: Option<String>,
    conversation: Option<String>,
) -> Result<CoachSnapshot, CoachError> {
    validate_request(days, project.as_deref(), conversation.as_deref())?;
    read_scoped_snapshot(db_path, Local::now(), days, project, conversation)
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 64 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub(crate) fn validate_request(
    days: u32,
    project: Option<&str>,
    conversation: Option<&str>,
) -> Result<(), CoachError> {
    if days != 7 && days != 30 {
        return Err(CoachError::InvalidDays);
    }
    if project.is_some_and(|id| !valid_id(id)) {
        return Err(CoachError::InvalidProject);
    }
    if conversation.is_some_and(|id| project.is_none() || !valid_id(id)) {
        return Err(CoachError::InvalidConversation);
    }
    Ok(())
}

pub(crate) fn database_path() -> Result<PathBuf, CoachError> {
    let override_dir =
        env::var_os("ZCODE_STORAGE_DIR").filter(|path| !path.to_string_lossy().trim().is_empty());
    let storage = override_dir.map(PathBuf::from).or_else(|| {
        ["USERPROFILE", "HOME"]
            .into_iter()
            .filter_map(env::var_os)
            .find(|path| !path.is_empty())
            .map(|home| PathBuf::from(home).join(".zcode"))
    });
    Ok(storage
        .ok_or(CoachError::DatabaseMissing)?
        .join("cli")
        .join("db")
        .join("db.sqlite"))
}

fn check_database_file(path: &Path) -> Result<(), CoachError> {
    match fs::metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(()),
        Ok(_) => Err(CoachError::DatabaseIncompatible),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Err(CoachError::DatabaseMissing),
        Err(_) => Err(CoachError::DatabaseError),
    }
}

pub(crate) fn open_database(path: &Path) -> Result<Connection, CoachError> {
    check_database_file(path)?;
    // Read the live WAL. URI/immutable mode and read-write fallback are unnecessary.
    let conn =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|err| {
            if err.sqlite_error_code() == Some(ErrorCode::CannotOpen) {
                check_database_file(path)
                    .err()
                    .unwrap_or_else(|| database_error(err))
            } else {
                database_error(err)
            }
        })?;
    conn.busy_timeout(Duration::from_millis(350))
        .map_err(database_error)?;
    conn.execute_batch(
        "PRAGMA query_only = ON; PRAGMA trusted_schema = OFF; PRAGMA temp_store = MEMORY;",
    )
    .map_err(database_error)?;
    Ok(conn)
}

pub(crate) fn database_error(err: rusqlite::Error) -> CoachError {
    match err.sqlite_error_code() {
        Some(ErrorCode::DatabaseBusy | ErrorCode::DatabaseLocked) => CoachError::DatabaseBusy,
        Some(ErrorCode::NotADatabase | ErrorCode::SchemaChanged) => {
            CoachError::DatabaseIncompatible
        }
        _ => CoachError::DatabaseError,
    }
}

pub(crate) fn schema_prepare_error(err: rusqlite::Error) -> CoachError {
    // The statements are fixed. A SQL prepare failure here includes missing required columns.
    match err {
        rusqlite::Error::SqlInputError { .. } => CoachError::DatabaseIncompatible,
        rusqlite::Error::SqliteFailure(error, _)
            if error.extended_code == rusqlite::ffi::SQLITE_ERROR =>
        {
            CoachError::DatabaseIncompatible
        }
        err => database_error(err),
    }
}

pub(crate) fn local_day_start(tz: &impl TimeZone, date: NaiveDate) -> Result<i64, CoachError> {
    let midnight = date.and_hms_opt(0, 0, 0).ok_or(CoachError::DatabaseError)?;
    if let Some(start) = tz.from_local_datetime(&midnight).earliest() {
        return Ok(start.timestamp_millis());
    }
    // Some zones advance clocks at midnight. Use the first representable local time,
    // including the next calendar date if a time-zone change skipped an entire date.
    (1..=86_400)
        .find_map(|seconds| {
            let local = midnight.checked_add_signed(TimeDelta::seconds(seconds))?;
            tz.from_local_datetime(&local)
                .earliest()
                .map(|start| start.timestamp_millis())
        })
        .ok_or(CoachError::DatabaseError)
}

pub(crate) fn display_id(namespace: &str, value: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(namespace);
    hash.update([0]);
    hash.update(value);
    format!("{:x}", hash.finalize())
}

fn normalized_windows_path(path: &str) -> String {
    let path = path.replace('\\', "/").to_lowercase();
    let path = if let Some(unc) = path.strip_prefix("//?/unc/") {
        format!("//{unc}")
    } else {
        path.strip_prefix("//?/").unwrap_or(&path).to_owned()
    };
    let prefix = if path.starts_with("//") {
        "//"
    } else if path.starts_with('/') {
        "/"
    } else {
        ""
    };
    let root_parts = if prefix == "//" {
        2
    } else if path.as_bytes().get(1) == Some(&b':') && path.as_bytes().get(2) == Some(&b'/') {
        1
    } else {
        0
    };
    let mut components = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if components.len() > root_parts && components.last() != Some(&"..") => {
                components.pop();
            }
            ".." if root_parts != 0 || !prefix.is_empty() => {}
            part => components.push(part),
        }
    }
    format!("{prefix}{}", components.join("/"))
}

fn project_info(directory: &str, internal_root: &str) -> CoachProject {
    let normalized = normalized_windows_path(directory);
    let is_internal = !internal_root.is_empty()
        && (normalized == internal_root
            || normalized
                .strip_prefix(internal_root)
                .is_some_and(|rest| rest.starts_with('/')));
    let basename = directory
        .rsplit(['/', '\\'])
        .map(str::trim)
        .find(|part| !part.is_empty())
        .filter(|part| !part.ends_with(':') && !matches!(*part, "." | ".."));
    let (key, name) = match (is_internal, basename) {
        (true, _) => ("internal".to_owned(), "ZCode 内部工作区"),
        (false, Some(name)) => (format!("name:{}", name.to_lowercase()), name),
        (false, None) => ("unnamed".to_owned(), "未命名工作区"),
    };
    CoachProject {
        id: display_id("project", &key),
        name: name.to_owned(),
        session_count: 0,
    }
}

fn internal_root(path: &Path) -> String {
    path.ancestors()
        .nth(3)
        .map(|root| normalized_windows_path(&root.join("workspace").to_string_lossy()))
        .unwrap_or_default()
}

fn clean_title(title: Option<String>) -> String {
    title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or("未命名对话")
        .to_owned()
}

/// One user conversation inside the selected period and scope.
pub(crate) struct ScopedSession {
    pub id: String,
    pub conversation: String,
    pub project: String,
    /// Human-readable workspace name; safe to show, unlike the id.
    pub project_name: String,
    pub title: String,
}

pub(crate) fn window_start<Tz: TimeZone>(now: &DateTime<Tz>, days: u32) -> Result<i64, CoachError> {
    let first_day = now
        .date_naive()
        .checked_sub_days(Days::new(u64::from(days.max(1) - 1)))
        .ok_or(CoachError::DatabaseError)?;
    local_day_start(&now.timezone(), first_day)
}

/// The same cohort and grouping as the snapshot, as a session list for deeper analysis.
pub(crate) fn scoped_sessions<Tz: TimeZone>(
    conn: &Connection,
    path: &Path,
    now: &DateTime<Tz>,
    days: u32,
    project: Option<&str>,
    conversation: Option<&str>,
) -> Result<Vec<ScopedSession>, CoachError> {
    validate_request(days, project, conversation)?;
    let start_ms = window_start(now, days)?;
    let internal_root = internal_root(path);
    let mut statement = conn
        .prepare(&format!(
            "SELECT s.id, s.directory, s.time_created, s.title
             FROM session AS s WHERE {ELIGIBLE_SESSIONS} ORDER BY s.time_created, s.id"
        ))
        .map_err(schema_prepare_error)?;
    let mut rows = statement
        .query(params![start_ms, now.timestamp_millis()])
        .map_err(database_error)?;
    let mut sessions = Vec::new();
    let mut project_seen = false;
    while let Some(row) = rows.next().map_err(database_error)? {
        let directory: String = row.get(1).map_err(database_error)?;
        let info = project_info(&directory, &internal_root);
        if project.is_some_and(|id| id != info.id) {
            continue;
        }
        project_seen = true;
        let id: String = row.get(0).map_err(database_error)?;
        let display = display_id("conversation", &id);
        if conversation.is_some_and(|wanted| wanted != display) {
            continue;
        }
        sessions.push(ScopedSession {
            id,
            conversation: display,
            project: info.id,
            project_name: info.name,
            title: clean_title(row.get(3).map_err(database_error)?),
        });
    }
    if project.is_some() && !project_seen {
        return Err(CoachError::InvalidProject);
    }
    if conversation.is_some() && sessions.is_empty() {
        return Err(CoachError::InvalidConversation);
    }
    Ok(sessions)
}

#[derive(Default)]
struct ToolScope {
    directories_json: Option<String>,
    session_id: Option<String>,
}

fn read_scoped_snapshot<Tz: TimeZone>(
    path: &Path,
    now: DateTime<Tz>,
    days: u32,
    project: Option<String>,
    conversation: Option<String>,
) -> Result<CoachSnapshot, CoachError> {
    validate_request(days, project.as_deref(), conversation.as_deref())?;
    let tz = now.timezone();
    let first_day = now
        .date_naive()
        .checked_sub_days(Days::new(u64::from(days - 1)))
        .ok_or(CoachError::DatabaseError)?;
    let start_ms = local_day_start(&tz, first_day)?;
    let now_ms = now.timestamp_millis();
    let dates = (0..u64::from(days))
        .map(|i| {
            first_day
                .checked_add_days(Days::new(i))
                .ok_or(CoachError::DatabaseError)
        })
        .collect::<Result<Vec<_>, _>>()?;

    // Use one read transaction so the project picker, daily series, and tool totals see
    // the same database snapshot even if ZCode is actively writing to the WAL.
    let mut conn = open_database(path)?;
    let tx = conn.transaction().map_err(database_error)?;
    let tables: u32 = tx.query_row(
        "SELECT count(*) FROM pragma_table_list
         WHERE schema = 'main' AND type = 'table' AND name IN ('session','session_task_link','part')",
        [], |row| row.get(0),
    ).map_err(schema_prepare_error)?;
    if tables != 3 {
        return Err(CoachError::DatabaseIncompatible);
    }

    let internal_root = internal_root(path);
    let mut groups = BTreeMap::<String, CoachProject>::new();
    let mut totals = vec![0; days as usize];
    let mut directories = std::collections::BTreeSet::new();
    let mut conversations = Vec::new();
    let mut selected_session_id = None;
    {
        let mut statement = tx
            .prepare(&format!(
                "SELECT s.id, s.directory, s.time_created, s.time_updated, s.title
                 FROM session AS s WHERE {ELIGIBLE_SESSIONS} ORDER BY s.directory, s.id"
            ))
            .map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![start_ms, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let directory: String = row.get(1).map_err(database_error)?;
            let created_ms: i64 = row.get(2).map_err(database_error)?;
            let created = DateTime::<Utc>::from_timestamp_millis(created_ms)
                .ok_or(CoachError::DatabaseError)?;
            let date = created.with_timezone(&tz).date_naive();
            let Ok(index) = dates.binary_search(&date) else {
                continue;
            };
            let info = project_info(&directory, &internal_root);
            let info = groups.entry(info.id.clone()).or_insert(info);
            info.session_count += 1;
            if project.is_none() {
                totals[index] += 1;
            } else if project.as_deref() == Some(info.id.as_str()) {
                directories.insert(directory);
                let session_id: String = row.get(0).map_err(database_error)?;
                let id = display_id("conversation", &session_id);
                if conversation.is_none() || conversation.as_deref() == Some(id.as_str()) {
                    totals[index] += 1;
                    if conversation.is_some() {
                        selected_session_id = Some(session_id);
                    }
                }
                conversations.push(CoachConversation {
                    id,
                    title: clean_title(row.get(4).map_err(database_error)?),
                    created_at: created_ms,
                    updated_at: row.get(3).map_err(database_error)?,
                });
            }
        }
    }
    if project.as_ref().is_some_and(|id| !groups.contains_key(id)) {
        return Err(CoachError::InvalidProject);
    }
    if conversation.is_some() && selected_session_id.is_none() {
        return Err(CoachError::InvalidConversation);
    }
    let mut projects: Vec<_> = groups.into_values().collect();
    projects.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    conversations.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| b.created_at.cmp(&a.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });

    let scope = ToolScope {
        directories_json: if project.is_some() && selected_session_id.is_none() {
            Some(serde_json::to_string(&directories).map_err(|_| CoachError::DatabaseError)?)
        } else {
            None
        },
        session_id: selected_session_id,
    };
    let (tools, total_tool_calls) = read_tools(&tx, start_ms, now_ms, &scope)?;
    tx.commit().map_err(database_error)?;

    Ok(CoachSnapshot {
        days,
        project,
        active_days: totals.iter().filter(|&&count| count > 0).count() as u32,
        total_sessions: totals.iter().sum(),
        daily: dates
            .into_iter()
            .zip(totals)
            .map(|(date, sessions)| CoachDay {
                date: date.to_string(),
                sessions,
            })
            .collect(),
        projects,
        conversations,
        conversation,
        tools,
        total_tool_calls,
    })
}

fn read_tools(
    conn: &Connection,
    start_ms: i64,
    now_ms: i64,
    scope: &ToolScope,
) -> Result<(Vec<CoachTool>, u64), CoachError> {
    // CROSS JOIN keeps the date-bounded session cohort on the outer side so SQLite
    // can do part.session_id index lookups. Date bounds also apply to each part.
    // Only the tool name leaves SQL. CASE guards malformed JSON and non-tool parts.
    let sql = format!("
        WITH names AS (
            SELECT CASE WHEN json_valid(p.data) THEN
                CASE WHEN json_extract(p.data, '$.type') = 'tool' THEN
                    lower(trim(CASE
                        WHEN json_type(p.data, '$.tool') = 'text' THEN json_extract(p.data, '$.tool')
                        WHEN json_type(p.data, '$.name') = 'text' THEN json_extract(p.data, '$.name')
                    END))
                END
            END AS name
            FROM session AS s CROSS JOIN part AS p ON p.session_id = s.id
            WHERE {ELIGIBLE_SESSIONS}
                AND (?3 IS NULL OR s.directory IN (SELECT value FROM json_each(?3)))
                AND (?4 IS NULL OR s.id = ?4)
                AND p.time_created BETWEEN s.time_created AND ?2
        ), counts AS (
            SELECT name, count(*) AS calls FROM names
            WHERE length(name) BETWEEN 1 AND 128
                AND instr(name, char(0)) = 0
                AND name NOT GLOB '*[^a-z0-9_.:-]*'
            GROUP BY name
        )
        SELECT name, calls, sum(calls) OVER () FROM counts
        ORDER BY calls DESC, name ASC LIMIT ?5
    ");
    let mut statement = conn.prepare(&sql).map_err(schema_prepare_error)?;
    let mut rows = statement
        .query(params![
            start_ms,
            now_ms,
            scope.directories_json,
            scope.session_id,
            TOOL_LIMIT
        ])
        .map_err(database_error)?;
    let mut tools = Vec::new();
    let mut total = 0;
    while let Some(row) = rows.next().map_err(database_error)? {
        tools.push(CoachTool {
            name: row.get(0).map_err(database_error)?,
            count: u64::try_from(row.get::<_, i64>(1).map_err(database_error)?)
                .map_err(|_| CoachError::DatabaseError)?,
        });
        total = u64::try_from(row.get::<_, i64>(2).map_err(database_error)?)
            .map_err(|_| CoachError::DatabaseError)?;
    }
    Ok((tools, total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;

    const SCHEMA: &str = "
        CREATE TABLE session (
            id TEXT PRIMARY KEY, directory TEXT NOT NULL, task_type TEXT NOT NULL,
            parent_id TEXT, time_created INTEGER NOT NULL, time_deleted INTEGER, title TEXT,
            time_updated INTEGER NOT NULL
        );
        CREATE INDEX session_task_type_idx ON session(task_type);
        CREATE TABLE session_task_link (child_session_id TEXT UNIQUE);
        CREATE TABLE part (session_id TEXT NOT NULL, time_created INTEGER NOT NULL, data TEXT);
        CREATE INDEX part_session_idx ON part(session_id);
    ";

    const ALPHA: &str = r"G:\私有目录\Alpha";
    const BETA: &str = "/private/another/Beta/";

    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 11, 18, 9, 0, 0)
            .single()
            .unwrap()
    }

    fn start(days: u32) -> i64 {
        local_day_start(
            &now().timezone(),
            now().date_naive() - Days::new(u64::from(days - 1)),
        )
        .unwrap()
    }

    fn fixture() -> (tempfile::TempDir, PathBuf, Connection) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("cli").join("db");
        fs::create_dir_all(&root).unwrap();
        let path = root.join("测试.sqlite");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(SCHEMA).unwrap();
        (dir, path, conn)
    }

    fn read_snapshot<Tz: TimeZone>(
        path: &Path,
        now: DateTime<Tz>,
        days: u32,
        project: Option<String>,
    ) -> Result<CoachSnapshot, CoachError> {
        read_scoped_snapshot(path, now, days, project, None)
    }

    fn session(
        conn: &Connection,
        id: &str,
        directory: &str,
        kind: &str,
        parent: Option<&str>,
        at: i64,
    ) {
        conn.execute(
            "INSERT INTO session VALUES (?1, ?2, ?3, ?4, ?5, NULL, 'private session title', ?5)",
            params![id, directory, kind, parent, at],
        )
        .unwrap();
    }

    fn part(conn: &Connection, id: &str, at: i64, json: &str) {
        conn.execute(
            "INSERT INTO part VALUES (?1, ?2, ?3)",
            params![id, at, json],
        )
        .unwrap();
    }

    #[test]
    fn local_midnight_now_and_rolling_day_count() {
        let (_dir, path, conn) = fixture();
        let first = start(7);
        let end = now().timestamp_millis();
        assert_eq!(
            DateTime::<Utc>::from_timestamp_millis(first)
                .unwrap()
                .to_rfc3339(),
            "2026-11-11T16:00:00+00:00"
        );
        session(&conn, "before-first", ALPHA, "interactive", None, first - 1);
        session(&conn, "at-first", ALPHA, "interactive", None, first);
        session(
            &conn,
            "before-today",
            ALPHA,
            "interactive",
            None,
            start(1) - 1,
        );
        session(&conn, "at-now", ALPHA, "interactive", None, end);
        session(&conn, "future", ALPHA, "interactive", None, end + 1);
        session(
            &conn,
            "before-thirty",
            BETA,
            "interactive",
            None,
            start(30) - 1,
        );

        let weekly = read_snapshot(&path, now(), 7, None).unwrap();
        assert_eq!(weekly.daily.len(), 7);
        assert_eq!(weekly.daily[0].date, "2026-11-12");
        assert_eq!(weekly.daily[0].sessions, 1);
        assert_eq!(weekly.daily[1].sessions, 0);
        assert_eq!(weekly.daily[5].date, "2026-11-17");
        assert_eq!(weekly.daily[5].sessions, 1);
        assert_eq!(weekly.daily[6].date, "2026-11-18");
        assert_eq!(weekly.daily[6].sessions, 1);
        assert_eq!(weekly.total_sessions, 3);
        assert_eq!(weekly.active_days, 3);

        let monthly = read_snapshot(&path, now(), 30, None).unwrap();
        assert_eq!(monthly.daily.len(), 30);
        assert_eq!(monthly.daily[0].date, "2026-10-20");
        assert_eq!(monthly.total_sessions, 4);
        assert_eq!(monthly.projects.len(), 1);
    }

    #[test]
    fn project_selection_keeps_complete_picker_and_excludes_workers() {
        let (_dir, path, conn) = fixture();
        let at = start(7);
        session(&conn, "alpha", ALPHA, "interactive", None, at);
        session(&conn, "beta", BETA, "interactive", None, at);
        session(&conn, "fork", ALPHA, "fork", Some("alpha"), at + 5);
        session(
            &conn,
            "other-range",
            "/elsewhere",
            "interactive",
            None,
            at - 1,
        );
        session(&conn, "deleted", "/excluded", "interactive", None, at);
        conn.execute(
            "UPDATE session SET time_deleted = 1 WHERE id = 'deleted'",
            [],
        )
        .unwrap();
        for (id, kind, parent) in [
            ("worker", "subagent_child", None),
            ("child", "interactive", Some("alpha")),
            ("workflow", "workflow_parent", None),
            ("workflow-child", "workflow_child", Some("alpha")),
            ("nested", "nested_workflow_child", Some("workflow-child")),
            ("side", "selection_side_chat", Some("alpha")),
            ("system", "system", None),
            ("linked", "interactive", None),
            ("linked-fork", "fork", Some("alpha")),
        ] {
            session(&conn, id, "/excluded", kind, parent, at);
            part(&conn, id, at, r#"{"type":"tool","tool":"worker-call"}"#);
        }
        conn.execute_batch("INSERT INTO session_task_link VALUES ('linked'),('linked-fork');")
            .unwrap();
        part(&conn, "alpha", at, r#"{"type":"tool","tool":"Bash"}"#);
        part(&conn, "beta", at, r#"{"type":"tool","tool":"Read"}"#);
        part(&conn, "fork", at + 4, r#"{"type":"tool","tool":"copied"}"#);
        part(&conn, "fork", at + 6, r#"{"type":"tool","name":"bash"}"#);
        part(
            &conn,
            "alpha",
            now().timestamp_millis() + 1,
            r#"{"type":"tool","tool":"future"}"#,
        );

        let all = read_snapshot(&path, now(), 7, None).unwrap();
        assert_eq!(all.total_sessions, 3);
        assert_eq!(all.total_tool_calls, 3);
        assert_eq!(
            all.projects
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            ["Alpha", "Beta"]
        );
        let alpha_id = all.projects[0].id.clone();
        let alpha = read_snapshot(&path, now(), 7, Some(alpha_id.clone())).unwrap();
        assert_eq!(alpha.project.as_deref(), Some(alpha_id.as_str()));
        assert_eq!(alpha.projects.len(), 2);
        assert_eq!(alpha.total_sessions, 2);
        assert_eq!(alpha.total_tool_calls, 2);
        assert_eq!(alpha.tools.len(), 1);
        assert_eq!(alpha.tools[0].name, "bash");
        assert_eq!(alpha.tools[0].count, 2);
        let payload = serde_json::to_string(&alpha).unwrap();
        assert!(!payload.contains("私有目录"));
        assert!(payload.contains("private session title"));
        assert!(all.conversations.is_empty());
        assert!(payload.contains("totalToolCalls"));
        assert_eq!(
            read_snapshot(&path, now(), 7, Some("0".repeat(64))).unwrap_err(),
            CoachError::InvalidProject
        );
    }

    #[test]
    fn groups_names_and_managed_workspaces_without_losing_conversations() {
        let (root, path, conn) = fixture();
        let managed = root.path().join("workspace");
        let draft = managed.join("draft-123").to_string_lossy().into_owned();
        let generated = managed
            .join("1234567890-id")
            .to_string_lossy()
            .to_uppercase()
            .replace(char::from(92), "/");
        let outside = root
            .path()
            .join("workspace-other")
            .join("draft-123")
            .to_string_lossy()
            .into_owned();
        let at = start(7);
        for (id, directory, delta, tool) in [
            ("first", ALPHA, 1, "read"),
            ("second", "/other/alpha/", 2, "write"),
            ("draft", draft.as_str(), 3, "draft"),
            ("generated", generated.as_str(), 4, "generated"),
            ("outside", outside.as_str(), 5, "outside"),
            ("unnamed", "C:\\", 6, "unnamed"),
        ] {
            session(&conn, id, directory, "interactive", None, at + delta);
            part(
                &conn,
                id,
                at + delta,
                &format!(
                    r#"{{"type":"tool","tool":"{tool}","state":{{"input":"private input","output":"private output"}}}}"#
                ),
            );
            part(
                &conn,
                id,
                at + delta,
                r#"{"type":"text","text":"private conversation content"}"#,
            );
        }
        conn.execute("UPDATE session SET title = '  ' WHERE id = 'generated'", [])
            .unwrap();
        conn.execute(
            "UPDATE session SET time_updated = ?1 WHERE id = 'first'",
            [at + 7],
        )
        .unwrap();
        let all = read_snapshot(&path, now(), 7, None).unwrap();
        assert_eq!(
            (all.total_sessions, all.total_tool_calls, all.projects.len()),
            (6, 6, 4)
        );
        let alpha = all
            .projects
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case("Alpha"))
            .unwrap();
        let internal = all
            .projects
            .iter()
            .find(|p| p.name == "ZCode 内部工作区")
            .unwrap();
        assert_eq!((alpha.session_count, internal.session_count), (2, 2));
        assert!(all.projects.iter().any(|p| p.name == "未命名工作区"));
        let group = read_snapshot(&path, now(), 7, Some(alpha.id.clone())).unwrap();
        assert_eq!((group.total_sessions, group.total_tool_calls), (2, 2));
        assert_eq!(group.conversations.len(), 2);
        let first = &group.conversations[0];
        assert_eq!(first.id, display_id("conversation", "first"));
        assert_eq!(first.title, group.conversations[1].title);
        assert_ne!(first.id, group.conversations[1].id);
        let single = read_scoped_snapshot(
            &path,
            now(),
            7,
            Some(alpha.id.clone()),
            Some(first.id.clone()),
        )
        .unwrap();
        assert_eq!((single.total_sessions, single.total_tool_calls), (1, 1));
        assert_eq!(single.tools[0].name, "read");
        let payload = serde_json::to_string(&single).unwrap();
        for private in [
            "私有目录",
            "private input",
            "private output",
            "private conversation content",
        ] {
            assert!(!payload.contains(private));
        }
        let internal_group = read_snapshot(&path, now(), 7, Some(internal.id.clone())).unwrap();
        assert_eq!(internal_group.conversations[0].title, "未命名对话");
        assert_eq!(internal_group.total_tool_calls, 2);
        assert_eq!(
            read_scoped_snapshot(
                &path,
                now(),
                7,
                Some(internal.id.clone()),
                Some(first.id.clone())
            )
            .unwrap_err(),
            CoachError::InvalidConversation
        );
    }

    #[test]
    fn tool_totals_survive_bad_json_and_top_list_truncation() {
        let (_dir, path, conn) = fixture();
        let at = start(7);
        session(&conn, "alpha", ALPHA, "interactive", None, at);
        for json in [
            r#"{"type":"tool","tool":"  ReAD  ","state":{"input":"private input","output":"private output"}}"#,
            r#"{"type":"tool","name":"read"}"#,
            "{malformed",
            r#"{"type":"text","name":"not-a-tool"}"#,
            r#"{"type":"tool","tool":{"input":"bad shape"}}"#,
            r#"{"type":"tool","tool":"not a tool identifier"}"#,
            r#"{"type":"tool","tool":"read\u0000secret"}"#,
        ] {
            part(&conn, "alpha", at, json);
        }
        for n in 0..25 {
            part(
                &conn,
                "alpha",
                at,
                &format!(r#"{{"type":"tool","tool":"unique-{n:02}"}}"#),
            );
        }
        let snapshot = read_snapshot(&path, now(), 7, None).unwrap();
        assert_eq!(snapshot.total_tool_calls, 27);
        assert_eq!(snapshot.tools.len(), 20);
        assert_eq!(snapshot.tools[0].name, "read");
        assert_eq!(snapshot.tools[0].count, 2);
        assert_eq!(snapshot.tools[1].name, "unique-00");
        assert_eq!(snapshot.tools[19].name, "unique-18");
        let payload = serde_json::to_string(&snapshot).unwrap();
        assert!(!payload.contains("private input"));
        assert!(!payload.contains("private output"));
    }

    #[test]
    fn empty_database_produces_zeroes_and_stable_errors() {
        let (_dir, path, _conn) = fixture();
        let empty = read_snapshot(&path, now(), 7, None).unwrap();
        assert!(empty.daily.iter().all(|day| day.sessions == 0));
        assert!(empty.projects.is_empty());
        assert!(empty.tools.is_empty());
        assert_eq!(empty.active_days, 0);
        assert_eq!(empty.total_sessions, 0);
        assert_eq!(empty.total_tool_calls, 0);
        assert_eq!(
            read_snapshot(&path, now(), 8, None).unwrap_err(),
            CoachError::InvalidDays
        );
        assert_eq!(
            read_snapshot(&path, now(), 7, Some(ALPHA.to_owned())).unwrap_err(),
            CoachError::InvalidProject
        );
        assert_eq!(
            serde_json::to_string(&CoachError::DatabaseIncompatible).unwrap(),
            r#""database_incompatible""#
        );
    }

    #[test]
    fn missing_invalid_and_busy_databases_have_distinct_errors() {
        let (dir, path, conn) = fixture();
        let missing = dir.path().join("missing.sqlite");
        assert_eq!(
            read_snapshot(&missing, now(), 7, None).unwrap_err(),
            CoachError::DatabaseMissing
        );
        assert!(!missing.exists());
        let malformed = dir.path().join("malformed.sqlite");
        fs::write(&malformed, b"synthetic invalid database").unwrap();
        assert_eq!(
            read_snapshot(&malformed, now(), 7, None).unwrap_err(),
            CoachError::DatabaseIncompatible
        );
        conn.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert_eq!(
            read_snapshot(&path, now(), 7, None).unwrap_err(),
            CoachError::DatabaseBusy
        );
        conn.execute_batch(
            "ROLLBACK; ALTER TABLE session RENAME COLUMN directory TO old_directory;",
        )
        .unwrap();
        assert_eq!(
            read_snapshot(&path, now(), 7, None).unwrap_err(),
            CoachError::DatabaseIncompatible
        );
        conn.execute_batch("DROP TABLE part; CREATE VIEW part AS SELECT 1;")
            .unwrap();
        assert_eq!(
            read_snapshot(&path, now(), 7, None).unwrap_err(),
            CoachError::DatabaseIncompatible
        );
    }

    #[test]
    fn read_only_connection_sees_committed_live_wal() {
        let (_dir, path, writer) = fixture();
        writer
            .execute_batch("PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;")
            .unwrap();
        session(&writer, "committed", ALPHA, "interactive", None, start(7));
        writer.execute_batch("BEGIN IMMEDIATE;").unwrap();
        session(&writer, "in-flight", BETA, "interactive", None, start(7));
        let first = read_snapshot(&path, now(), 7, None).unwrap();
        assert_eq!(first.total_sessions, 1);
        writer.execute_batch("COMMIT;").unwrap();
        let second = read_snapshot(&path, now(), 7, None).unwrap();
        assert_eq!(second.total_sessions, 2);
        let reader = open_database(&path).unwrap();
        reader.execute_batch("PRAGMA query_only = OFF;").unwrap();
        assert_eq!(
            reader
                .execute("DELETE FROM session", [])
                .unwrap_err()
                .sqlite_error_code(),
            Some(ErrorCode::ReadOnly)
        );
    }

    #[test]
    #[ignore = "reads only metadata and tool aggregates from the live ZCode database"]
    fn live_aggregate_smoke() {
        let snapshot = read_snapshot(&database_path().unwrap(), Local::now(), 7, None).unwrap();
        assert_eq!(snapshot.daily.len(), 7);
        assert_eq!(
            snapshot.total_sessions,
            snapshot.daily.iter().map(|day| day.sessions).sum::<u64>()
        );
        assert!(
            snapshot.total_tool_calls >= snapshot.tools.iter().map(|tool| tool.count).sum::<u64>()
        );
    }
}
