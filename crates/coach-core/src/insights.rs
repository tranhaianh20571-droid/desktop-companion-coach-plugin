// Local Coach analysis over the read-only ZCode session store.
// Rules and thresholds follow microsoft/AI-Engineering-Coach @ e8e2eec (MIT), adapted where
// ZCode's agentic turns differ; see THIRD_PARTY_NOTICES.md. Only aggregates and short,
// masked excerpts leave this module.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    path::Path,
    sync::OnceLock,
};

use chrono::{DateTime, Datelike, Days, Local, TimeZone, Timelike, Utc};
use regex::Regex;
use rusqlite::{params, Connection};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::db::{
    database_error, open_database, schema_prepare_error, scoped_sessions, validate_request,
    CoachError, ScopedSession,
};

const EXCERPT: usize = 160;

// ---------- public payload ----------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CoachInsights {
    pub days: u32,
    pub project: Option<String>,
    pub conversation: Option<String>,
    pub sessions: u64,
    pub prompts: PromptStats,
    pub usage: UsageStats,
    pub rhythm: RhythmStats,
    pub output: OutputStats,
    pub clusters: Vec<Cluster>,
    pub findings: Vec<Finding>,
    pub groups: Vec<GroupScore>,
    pub turns: Vec<TurnView>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptStats {
    pub count: u64,
    pub average_chars: u64,
    pub median_chars: u64,
    pub buckets: Vec<Bucket>,
    pub short_rate: f64,
    pub constraint_rate: f64,
    pub structured_first_rate: f64,
    pub multi_turn_sessions: u64,
    pub file_ref_rate: f64,
    pub per_session: f64,
    pub curiosity: Curiosity,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Curiosity {
    pub inquiry: u64,
    pub execution: u64,
    pub other: u64,
    pub inquiry_share: f64,
    pub tier: &'static str,
}

#[derive(Debug, Serialize)]
pub struct Bucket {
    pub label: &'static str,
    pub count: u64,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageStats {
    pub replies: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub reasoning_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub cost: f64,
    pub cache_rate: f64,
    pub models: Vec<ModelShare>,
    pub compactions: u64,
    pub context_exceeded: u64,
    pub tool_calls: u64,
    pub tool_errors: u64,
    pub tool_error_rate: f64,
    pub error_tools: Vec<NamedCount>,
    pub cancelled_turns: u64,
    pub failed_replies: u64,
    pub median_first_token_ms: Option<u64>,
    pub median_turn_ms: Option<u64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelShare {
    pub name: String,
    pub replies: u64,
    pub tokens: u64,
    pub cost: f64,
}

#[derive(Debug, Serialize)]
pub struct NamedCount {
    pub name: String,
    pub count: u64,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RhythmStats {
    pub hours: Vec<u64>,
    pub weekdays: Vec<u64>,
    pub active_days: u64,
    pub work_hours: f64,
    pub streak: u64,
    pub late_night_share: f64,
    pub weekend_share: f64,
    pub flow_average: Option<f64>,
    pub flows: Vec<FlowView>,
    pub mega_sessions: u64,
    pub abandoned_sessions: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FlowView {
    pub conversation: String,
    pub project: String,
    pub title: String,
    pub score: u32,
    pub label: &'static str,
    pub prompts: u64,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputStats {
    pub added: u64,
    pub removed: u64,
    pub net: i64,
    pub files: u64,
    pub edits: u64,
    pub writes: u64,
    pub languages: Vec<NamedCount>,
    pub markdown_share: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Cluster {
    pub id: String,
    pub count: u64,
    pub sessions: u64,
    pub excerpt: String,
    pub saved_minutes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Evidence {
    pub conversation: String,
    pub project: String,
    pub title: String,
    pub at: i64,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub id: &'static str,
    pub group: &'static str,
    pub title: &'static str,
    pub status: &'static str,
    pub severity: &'static str,
    pub metric: String,
    pub threshold: &'static str,
    pub fix: &'static str,
    pub example: Option<&'static str>,
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupScore {
    pub id: &'static str,
    pub name: &'static str,
    pub score: u32,
    pub triggered: u64,
    pub evaluated: u64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TurnView {
    pub index: u64,
    pub at: i64,
    pub excerpt: String,
    pub chars: u64,
    pub tools: u64,
    pub lines: u64,
    pub output_tokens: u64,
    pub elapsed_ms: Option<i64>,
    pub flags: Vec<TurnFlag>,
}

#[derive(Debug, Serialize)]
pub struct TurnFlag {
    pub code: &'static str,
    pub label: &'static str,
    pub tip: &'static str,
}

// ---------- text helpers ----------

fn re(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("static regex"))
}

fn is_cjk(c: char) -> bool {
    matches!(c as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x3040..=0x30FF | 0xAC00..=0xD7AF)
}

/// Upstream thresholds count English characters. A CJK character carries roughly two.
pub(crate) fn effective_len(text: &str) -> usize {
    text.trim()
        .chars()
        .map(|c| if is_cjk(c) { 2 } else { 1 })
        .sum()
}

pub(crate) fn mask_secrets(text: &str) -> String {
    static RULES: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    let rules = RULES.get_or_init(|| {
        [
            (r"-----BEGIN [A-Z ]*PRIVATE KEY-----[\s\S]*?-----END [A-Z ]*PRIVATE KEY-----", "[私钥]"),
            (r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}", "[令牌]"),
            (r"\b(?:sk|pk|rk)-[A-Za-z0-9_-]{16,}", "[密钥]"),
            (r"\b(?:ghp|gho|ghu|ghs|github_pat|glpat|xox[abpr])[-_][A-Za-z0-9_-]{16,}", "[令牌]"),
            (r"\bAKIA[0-9A-Z]{16}\b", "[密钥]"),
            (r"(?i)\bbearer\s+[A-Za-z0-9._~+/=-]{12,}", "Bearer [令牌]"),
            (r"(?i)((?:api[_-]?key|access[_-]?token|token|secret|password|passwd|pwd|密码|密钥|令牌)\s*[:=：]\s*)[^\s,;'\x22]{4,}", "${1}[已隐藏]"),
            (r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}", "[邮箱]"),
            (r"(?i)\b[A-Z]:[\\/]Users[\\/][^\\/\s]+", "%USERPROFILE%"),
            (r"\b[A-Fa-f0-9]{40,}\b", "[长串]"),
            (r"\b[A-Za-z0-9+/]{48,}={0,2}", "[长串]"),
        ]
        .into_iter()
        .map(|(p, r)| (Regex::new(p).expect("static regex"), r))
        .collect()
    });
    let mut out = text.to_owned();
    for (rule, replacement) in rules {
        out = rule.replace_all(&out, *replacement).into_owned();
    }
    out
}

pub(crate) fn clip(text: &str, max: usize) -> String {
    let collapsed = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let masked = mask_secrets(&collapsed);
    let mut chars = masked.chars();
    let head: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn has_constraint(text: &str) -> bool {
    static C: OnceLock<Regex> = OnceLock::new();
    re(&C, r"(?i)\b(must|should|don'?t|do not|only|avoid|never|without|at most|at least|limit|ensure|exactly|keep)\b|不要|别再|不得|只(能|改|用|需|要|在)|仅|必须|务必|不能|禁止|避免|保留|不改|至少|最多|限制|确保|验收|不超过|以内|不准")
        .is_match(text)
}

fn is_structured(text: &str) -> bool {
    static BULLET: OnceLock<Regex> = OnceLock::new();
    static LABEL: OnceLock<Regex> = OnceLock::new();
    let bullet = re(&BULLET, r"^\s*(?:[-*•]|\d+[.)、]|（\d+）|\(\d+\))\s*\S");
    let label = re(
        &LABEL,
        r"(?im)^\s*#{1,6}\s|(目标|验收|步骤|要求|背景|约束|范围|计划|输出|goal|acceptance|requirements?|steps|constraints|context|scope|plan)\s*[:：]",
    );
    text.lines().filter(|line| bullet.is_match(line)).count() >= 3
        || (label.is_match(text) && effective_len(text) >= 80)
}

fn is_question(text: &str) -> bool {
    static Q: OnceLock<Regex> = OnceLock::new();
    let last = text.trim().lines().last().unwrap_or_default().trim();
    re(&Q, r"(?i)[?？]\s*$|^(为什么|怎么|如何|什么|是否|能否|可不可以|有没有|哪|谁|多少|what|why|how|which|when|where|who|is|are|can|could|should|does|do)\b|[吗呢][?？。！]?\s*$")
        .is_match(last)
}

fn is_frustrated(text: &str) -> bool {
    static F: OnceLock<Regex> = OnceLock::new();
    effective_len(text) >= 10
        && re(&F, r"(?i)\b(wtf|ugh|still (not|wrong|broken|failing)|why (is|does|did) (it|this) still)\b|!!|！！|？？|\?\?|为什么还|怎么还|又错|还是不行|还是没|还是错|到底|搞什么|无语|气死|离谱|又来了|说了多少遍|听不懂")
            .is_match(text)
}

fn is_profane(text: &str) -> bool {
    static P: OnceLock<Regex> = OnceLock::new();
    re(&P, r"(?i)\b(fuck\w*|shit\w*|bullshit|bitch|crap)\b|傻[逼比屄]|妈的|他妈|卧槽|我操|操你|狗屎|废物")
        .is_match(text)
}

fn is_shouting(text: &str) -> bool {
    let letters: Vec<char> = text.chars().filter(char::is_ascii_alphabetic).collect();
    letters.len() >= 10
        && letters.iter().filter(|c| c.is_ascii_uppercase()).count() * 10 >= letters.len() * 9
}

fn filler_count(text: &str) -> usize {
    static F: OnceLock<Regex> = OnceLock::new();
    re(&F, r"(?i)\b(please|basically|actually|just|really|kind of|sort of|very)\b|麻烦|请你|帮我|一下|那个|就是|然后|其实|基本上|好像|有点")
        .find_iter(text)
        .count()
}

fn mentions_files(text: &str) -> bool {
    static F: OnceLock<Regex> = OnceLock::new();
    re(&F, r"(?i)[A-Z]:[\\/]|(?:^|[\s(（`'\x22])\.{0,2}/[\w.-]+/|\b[\w-]+\.(rs|ts|tsx|js|jsx|mjs|py|md|json|toml|ya?ml|css|scss|html|vue|go|java|kt|c|cc|cpp|h|hpp|cs|sql|txt|docx|pdf|xlsx|pptx|sh|ps1)\b")
        .is_match(text)
}

fn asks_verification(text: &str) -> bool {
    static V: OnceLock<Regex> = OnceLock::new();
    re(&V, r"(?i)\b(test|verify|check|review|run|build|lint)\b|测试|验证|检查|核对|运行|构建|跑一下|审查|确认|对比")
        .is_match(text)
}

fn mentions_spec(text: &str) -> bool {
    static S: OnceLock<Regex> = OnceLock::new();
    re(&S, r"(?i)\b[\w-]*(spec|design|plan|prd|readme|requirements?)[\w-]*\.md\b|设计文档|需求文档|方案文档|按照?(计划|方案|文档)")
        .is_match(text)
}

/// Skill Finder fingerprint: normalize, take the first four meaningful tokens, sort.
fn fingerprint(text: &str) -> Option<String> {
    static CODE: OnceLock<Regex> = OnceLock::new();
    static STR: OnceLock<Regex> = OnceLock::new();
    static PATH: OnceLock<Regex> = OnceLock::new();
    static NUM: OnceLock<Regex> = OnceLock::new();
    static TOKEN: OnceLock<Regex> = OnceLock::new();
    if effective_len(text) < 15 {
        return None;
    }
    let lower = text.to_lowercase();
    let lower = re(&CODE, r"(?s)```.*?```|`[^`]+`").replace_all(&lower, " code ");
    let lower =
        re(&STR, r#""[^"\n]{1,200}"|“[^”\n]{1,200}”|'[^'\n]{1,200}'"#).replace_all(&lower, " str ");
    let lower = re(
        &PATH,
        r"[a-z]:[\\/]\S+|(?:\.{0,2}/)?[\w.-]+(?:/[\w.-]+)+|\b[\w-]+\.\w{1,5}\b",
    )
    .replace_all(&lower, " path ");
    let lower = re(&NUM, r"\d+(?:\.\d+)?").replace_all(&lower, " num ");
    const STOP: &[&str] = &[
        "the", "a", "an", "to", "of", "and", "in", "for", "is", "it", "this", "that", "please",
        "can", "you", "me", "i",
    ];
    let mut tokens = Vec::new();
    for m in re(&TOKEN, r"[a-z_]{2,}|[\p{Han}]+").find_iter(&lower) {
        let word = m.as_str();
        if word.chars().next().is_some_and(is_cjk) {
            let chars: Vec<char> = word
                .chars()
                .filter(|c| !"的了吗呢吧啊一下请帮我你".contains(*c))
                .collect();
            for pair in chars.chunks(2) {
                tokens.push(pair.iter().collect::<String>());
            }
        } else if !STOP.contains(&word) {
            tokens.push(word.to_owned());
        }
        if tokens.len() >= 4 {
            break;
        }
    }
    if tokens.len() < 2 {
        return None;
    }
    tokens.truncate(4);
    tokens.sort();
    Some(tokens.join("|"))
}

fn median(values: &mut [i64]) -> Option<i64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    Some(values[values.len() / 2])
}

fn ratio(part: u64, whole: u64) -> f64 {
    if whole == 0 {
        0.0
    } else {
        part as f64 / whole as f64
    }
}

fn pct(value: f64) -> String {
    format!("{:.0}%", value * 100.0)
}

// ---------- loaded rows ----------

struct Prompt {
    session: usize,
    id: String,
    at: i64,
    text: String,
    files: u64,
    variant: Option<String>,
}

struct Reply {
    session: usize,
    at: i64,
    done: Option<i64>,
    model: Option<String>,
    input: u64,
    output: u64,
    reasoning: u64,
    cache_read: u64,
    cache_write: u64,
    cost: f64,
    finish: Option<String>,
    failed: bool,
    yolo: bool,
    plan: bool,
}

struct ToolRow {
    session: usize,
    at: i64,
    name: String,
    error: bool,
    added: u64,
    removed: u64,
    write: bool,
    file: Option<String>,
}

struct TurnRow {
    session: usize,
    at: i64,
    user_message: Option<String>,
    cancelled: bool,
    exceeded: bool,
    duration: Option<i64>,
    first_token: Option<i64>,
}

#[derive(Default, Clone)]
struct TurnAgg {
    tools: u64,
    action: bool,
    added: u64,
    max_output: u64,
    output: u64,
    max_input: u64,
    end: Option<i64>,
    cancelled: bool,
    exceeded: bool,
    first_token: Option<i64>,
}

struct Data {
    sessions: Vec<ScopedSession>,
    prompts: Vec<Prompt>,
    replies: Vec<Reply>,
    tools: Vec<ToolRow>,
    turns: Vec<TurnRow>,
    compactions: Vec<u64>,
    instructions: Vec<bool>,
}

fn jx(column: &str, path: &str) -> String {
    format!("CASE WHEN json_valid({column}) THEN json_extract({column}, '{path}') END")
}

fn lines_sql(expr: &str) -> String {
    format!("CASE WHEN {expr} IS NULL OR {expr} = '' THEN 0 ELSE length({expr}) - length(replace({expr}, char(10), '')) + 1 END")
}

fn table_exists(conn: &Connection, name: &str) -> Result<bool, CoachError> {
    conn.query_row(
        "SELECT count(*) FROM pragma_table_list WHERE schema = 'main' AND type = 'table' AND name = ?1",
        [name],
        |row| row.get::<_, i64>(0),
    )
    .map(|count| count > 0)
    .map_err(schema_prepare_error)
}

fn opt_u64(value: Option<f64>) -> u64 {
    value
        .filter(|v| v.is_finite() && *v > 0.0)
        .map_or(0, |v| v as u64)
}

fn load(conn: &Connection, sessions: Vec<ScopedSession>, now_ms: i64) -> Result<Data, CoachError> {
    for table in ["message", "part"] {
        if !table_exists(conn, table)? {
            return Err(CoachError::DatabaseIncompatible);
        }
    }
    let index: HashMap<String, usize> = sessions
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.clone(), i))
        .collect();
    let ids = serde_json::to_string(&sessions.iter().map(|s| s.id.as_str()).collect::<Vec<_>>())
        .map_err(|_| CoachError::DatabaseError)?;
    let mut data = Data {
        compactions: vec![0; sessions.len()],
        instructions: vec![false; sessions.len()],
        sessions,
        prompts: Vec::new(),
        replies: Vec::new(),
        tools: Vec::new(),
        turns: Vec::new(),
    };
    if data.sessions.is_empty() {
        return Ok(data);
    }

    let prompt_sql = format!(
        "SELECT m.session_id, m.id, m.time_created, {variant},
            (SELECT group_concat(t, char(10)) FROM (
                SELECT {text} AS t FROM part AS p WHERE p.message_id = m.id
                  AND {ptype} = 'text' AND coalesce({psyn}, 0) = 0
                ORDER BY p.time_created, p.id)),
            (SELECT count(*) FROM part AS p WHERE p.message_id = m.id AND {ptype} = 'file')
         FROM message AS m
         WHERE m.session_id IN (SELECT value FROM json_each(?1)) AND m.time_created <= ?2
           AND {role} = 'user' AND {vis} IS NULL AND coalesce({msyn}, 0) = 0
           AND coalesce({kind}, 'user_prompt') = 'user_prompt'
         ORDER BY m.time_created, m.id",
        variant = jx("m.data", "$.model.variant"),
        text = jx("p.data", "$.text"),
        ptype = jx("p.data", "$.type"),
        psyn = jx("p.data", "$.synthetic"),
        role = jx("m.data", "$.role"),
        vis = jx("m.data", "$.visibility"),
        msyn = jx("m.data", "$.synthetic"),
        kind = jx("m.data", "$.semantics.kind"),
    );
    {
        let mut statement = conn.prepare(&prompt_sql).map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![ids, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let session: String = row.get(0).map_err(database_error)?;
            let text: Option<String> = row.get(4).map_err(database_error)?;
            let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
                continue;
            };
            let Some(&session) = index.get(&session) else {
                continue;
            };
            data.prompts.push(Prompt {
                session,
                id: row.get(1).map_err(database_error)?,
                at: row.get(2).map_err(database_error)?,
                variant: row.get::<_, Option<String>>(3).map_err(database_error)?,
                text,
                files: row.get::<_, i64>(5).map_err(database_error)?.max(0) as u64,
            });
        }
    }

    let reply_sql = format!(
        "SELECT m.session_id, m.time_created, {done}, coalesce({model_a}, {model_b}),
            {input}, {output}, {reasoning}, {cread}, {cwrite}, {cost}, {finish}, {error}, {mode}, {plan}
         FROM message AS m
         WHERE m.session_id IN (SELECT value FROM json_each(?1)) AND m.time_created <= ?2
           AND {role} = 'assistant'
         ORDER BY m.time_created, m.id",
        done = jx("m.data", "$.time.completed"),
        model_a = jx("m.data", "$.modelId"),
        model_b = jx("m.data", "$.modelID"),
        input = jx("m.data", "$.tokens.input"),
        output = jx("m.data", "$.tokens.output"),
        reasoning = jx("m.data", "$.tokens.reasoning"),
        cread = jx("m.data", "$.tokens.cache.read"),
        cwrite = jx("m.data", "$.tokens.cache.write"),
        cost = jx("m.data", "$.cost"),
        finish = jx("m.data", "$.finish"),
        error = jx("m.data", "$.error.name"),
        mode = jx("m.data", "$.mode"),
        plan = jx("m.data", "$.planEnabled"),
        role = jx("m.data", "$.role"),
    );
    {
        let mut statement = conn.prepare(&reply_sql).map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![ids, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let session: String = row.get(0).map_err(database_error)?;
            let Some(&session) = index.get(&session) else {
                continue;
            };
            let num = |i: usize| -> Result<Option<f64>, CoachError> {
                row.get::<_, Option<f64>>(i).map_err(database_error)
            };
            let finish: Option<String> = row.get(10).map_err(database_error)?;
            let error: Option<String> = row.get(11).map_err(database_error)?;
            data.replies.push(Reply {
                session,
                at: row.get(1).map_err(database_error)?,
                done: num(2)?.map(|v| v as i64),
                model: row.get(3).map_err(database_error)?,
                input: opt_u64(num(4)?),
                output: opt_u64(num(5)?),
                reasoning: opt_u64(num(6)?),
                cache_read: opt_u64(num(7)?),
                cache_write: opt_u64(num(8)?),
                cost: num(9)?.filter(|v| v.is_finite() && *v > 0.0).unwrap_or(0.0),
                failed: error.is_some() || matches!(finish.as_deref(), Some("failed" | "error")),
                finish,
                yolo: row
                    .get::<_, Option<String>>(12)
                    .map_err(database_error)?
                    .as_deref()
                    == Some("yolo"),
                plan: num(13)?.is_some_and(|v| v > 0.0),
            });
        }
    }

    let tool_name = format!(
        "lower(trim(coalesce({}, {})))",
        jx("p.data", "$.tool"),
        jx("p.data", "$.name")
    );
    let new_text = jx("p.data", "$.state.input.new_string");
    let old_text = jx("p.data", "$.state.input.old_string");
    let content = jx("p.data", "$.state.input.content");
    let tool_sql = format!(
        "SELECT p.session_id, p.time_created, {tool_name}, {status},
            CASE WHEN {tool_name} IN ('edit','multiedit') THEN {new_lines}
                 WHEN {tool_name} = 'write' THEN {content_lines} ELSE 0 END,
            CASE WHEN {tool_name} IN ('edit','multiedit') THEN {old_lines} ELSE 0 END,
            CASE WHEN {tool_name} IN ('edit','multiedit','write') THEN {file} END
         FROM part AS p
         WHERE p.session_id IN (SELECT value FROM json_each(?1)) AND p.time_created <= ?2
           AND {ptype} = 'tool'
         ORDER BY p.time_created, p.id",
        status = jx("p.data", "$.state.status"),
        new_lines = lines_sql(&new_text),
        content_lines = lines_sql(&content),
        old_lines = lines_sql(&old_text),
        file = jx("p.data", "$.state.input.file_path"),
        ptype = jx("p.data", "$.type"),
    );
    {
        let mut statement = conn.prepare(&tool_sql).map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![ids, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let session: String = row.get(0).map_err(database_error)?;
            let Some(&session) = index.get(&session) else {
                continue;
            };
            let Some(name) = row.get::<_, Option<String>>(2).map_err(database_error)? else {
                continue;
            };
            if name.is_empty() || name.len() > 128 {
                continue;
            }
            let status: Option<String> = row.get(3).map_err(database_error)?;
            data.tools.push(ToolRow {
                session,
                at: row.get(1).map_err(database_error)?,
                write: name == "write",
                error: status.as_deref() == Some("error"),
                added: row.get::<_, i64>(4).map_err(database_error)?.max(0) as u64,
                removed: row.get::<_, i64>(5).map_err(database_error)?.max(0) as u64,
                file: row.get(6).map_err(database_error)?,
                name,
            });
        }
    }

    {
        let sql = format!(
            "SELECT p.session_id, count(*) FROM part AS p
             WHERE p.session_id IN (SELECT value FROM json_each(?1)) AND p.time_created <= ?2
               AND {} = 'compaction' GROUP BY p.session_id",
            jx("p.data", "$.type")
        );
        let mut statement = conn.prepare(&sql).map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![ids, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let session: String = row.get(0).map_err(database_error)?;
            if let Some(&i) = index.get(&session) {
                data.compactions[i] = row.get::<_, i64>(1).map_err(database_error)?.max(0) as u64;
            }
        }
    }

    {
        // Instruction files arrive as synthetic context. Only presence is recorded.
        let sql = format!(
            "SELECT DISTINCT p.session_id FROM part AS p
             WHERE p.session_id IN (SELECT value FROM json_each(?1)) AND p.time_created <= ?2
               AND {} = 'text' AND coalesce({}, 0) = 1
               AND (instr(p.data, 'AGENTS.md') > 0 OR instr(p.data, 'CLAUDE.md') > 0)",
            jx("p.data", "$.type"),
            jx("p.data", "$.synthetic")
        );
        let mut statement = conn.prepare(&sql).map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![ids, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let session: String = row.get(0).map_err(database_error)?;
            if let Some(&i) = index.get(&session) {
                data.instructions[i] = true;
            }
        }
    }

    if table_exists(conn, "turn_usage")? {
        let mut statement = conn
            .prepare(
                "SELECT session_id, started_at, user_message_id, status, cancelled_by_user,
                        context_exceeded, duration_ms, time_to_first_token_ms
                 FROM turn_usage
                 WHERE session_id IN (SELECT value FROM json_each(?1)) AND started_at <= ?2
                 ORDER BY started_at",
            )
            .map_err(schema_prepare_error)?;
        let mut rows = statement
            .query(params![ids, now_ms])
            .map_err(database_error)?;
        while let Some(row) = rows.next().map_err(database_error)? {
            let session: String = row.get(0).map_err(database_error)?;
            let Some(&session) = index.get(&session) else {
                continue;
            };
            let status: Option<String> = row.get(3).map_err(database_error)?;
            let flag = |i: usize| -> Result<bool, CoachError> {
                Ok(row
                    .get::<_, Option<i64>>(i)
                    .map_err(database_error)?
                    .unwrap_or(0)
                    != 0)
            };
            data.turns.push(TurnRow {
                session,
                at: row
                    .get::<_, Option<i64>>(1)
                    .map_err(database_error)?
                    .unwrap_or(0),
                user_message: row.get(2).map_err(database_error)?,
                cancelled: flag(4)? || status.as_deref() == Some("cancelled"),
                exceeded: flag(5)?,
                duration: row.get(6).map_err(database_error)?,
                first_token: row.get(7).map_err(database_error)?,
            });
        }
    }
    Ok(data)
}

// ---------- analysis ----------

struct Analysis<'a> {
    data: &'a Data,
    /// prompt indices per session, in time order
    by_session: Vec<Vec<usize>>,
    turns: Vec<TurnAgg>,
}

fn last_prompt(
    by_session: &[Vec<usize>],
    prompts: &[Prompt],
    session: usize,
    at: i64,
) -> Option<usize> {
    let list = by_session.get(session)?;
    let pos = list.partition_point(|&i| prompts[i].at <= at);
    pos.checked_sub(1).map(|p| list[p])
}

fn analyze(data: &Data) -> Analysis<'_> {
    let mut by_session = vec![Vec::new(); data.sessions.len()];
    for (i, prompt) in data.prompts.iter().enumerate() {
        by_session[prompt.session].push(i);
    }
    let mut turns = vec![TurnAgg::default(); data.prompts.len()];
    const ACTION: &[&str] = &[
        "edit",
        "write",
        "multiedit",
        "apply_patch",
        "bash",
        "notebookedit",
    ];
    for tool in &data.tools {
        if let Some(i) = last_prompt(&by_session, &data.prompts, tool.session, tool.at) {
            let turn = &mut turns[i];
            turn.tools += 1;
            turn.action |= ACTION.contains(&tool.name.as_str());
            turn.added += tool.added;
        }
    }
    for reply in &data.replies {
        if let Some(i) = last_prompt(&by_session, &data.prompts, reply.session, reply.at) {
            let turn = &mut turns[i];
            turn.output += reply.output;
            turn.max_output = turn.max_output.max(reply.output);
            turn.max_input = turn.max_input.max(reply.input.max(reply.cache_read));
            let end = reply.done.unwrap_or(reply.at);
            turn.end = Some(turn.end.map_or(end, |e| e.max(end)));
            if reply.finish.as_deref() == Some("interrupted") {
                turn.cancelled = true;
            }
            if reply.finish.as_deref() == Some("length") {
                turn.exceeded = true;
            }
        }
    }
    let by_id: HashMap<&str, usize> = data
        .prompts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.as_str(), i))
        .collect();
    for row in &data.turns {
        let target = row
            .user_message
            .as_deref()
            .and_then(|id| by_id.get(id).copied())
            .or_else(|| last_prompt(&by_session, &data.prompts, row.session, row.at));
        if let Some(i) = target {
            let turn = &mut turns[i];
            turn.cancelled |= row.cancelled;
            turn.exceeded |= row.exceeded;
            if turn.first_token.is_none() {
                turn.first_token = row.first_token;
            }
            if let Some(duration) = row.duration {
                let end = row.at + duration;
                turn.end = Some(turn.end.map_or(end, |e| e.max(end)));
            }
        }
    }
    Analysis {
        data,
        by_session,
        turns,
    }
}

impl Analysis<'_> {
    fn prompt(&self, i: usize) -> &Prompt {
        &self.data.prompts[i]
    }

    fn evidence(&self, picks: impl IntoIterator<Item = usize>) -> Vec<Evidence> {
        let mut picks: Vec<usize> = picks.into_iter().collect();
        picks.sort_by_key(|&i| std::cmp::Reverse(self.prompt(i).at));
        picks
            .into_iter()
            .take(3)
            .map(|i| {
                let prompt = self.prompt(i);
                let session = &self.data.sessions[prompt.session];
                Evidence {
                    conversation: session.conversation.clone(),
                    project: session.project.clone(),
                    title: session.title.clone(),
                    at: prompt.at,
                    excerpt: clip(&prompt.text, EXCERPT),
                }
            })
            .collect()
    }

    fn session_evidence(&self, sessions: impl IntoIterator<Item = usize>) -> Vec<Evidence> {
        self.evidence(
            sessions
                .into_iter()
                .filter_map(|s| self.by_session[s].first().copied()),
        )
    }

    fn turn_gap_after(&self, i: usize) -> Option<i64> {
        let prompt = self.prompt(i);
        let list = &self.by_session[prompt.session];
        let pos = list.iter().position(|&p| p == i)?;
        let next = *list.get(pos + 1)?;
        Some(self.prompt(next).at - self.turns[i].end.unwrap_or(prompt.at))
    }
}

fn local_time(ms: i64) -> Option<DateTime<Local>> {
    DateTime::<Utc>::from_timestamp_millis(ms).map(|t| t.with_timezone(&Local))
}

fn flow_score(a: &Analysis, session: usize) -> Option<(u32, &'static str)> {
    let list = &a.by_session[session];
    if list.len() < 3 {
        return None;
    }
    let mut rapid = 0;
    let mut gaps = 0;
    let mut latencies = Vec::new();
    for (pos, &i) in list.iter().enumerate() {
        let prompt = a.prompt(i);
        if let Some(end) = a.turns[i].end {
            latencies.push(end - prompt.at);
        }
        if let Some(&next) = list.get(pos + 1) {
            gaps += 1;
            let end = a.turns[i].end.unwrap_or(prompt.at);
            if a.prompt(next).at - end <= 30_000 {
                rapid += 1;
            }
        }
    }
    let rapid = ratio(rapid, gaps) * 100.0;
    // Agentic turns run for minutes, so the latency ladder is six times the upstream one.
    let latency = match median(&mut latencies).map(|ms| ms / 1000) {
        Some(s) if s <= 60 => 100.0,
        Some(s) if s <= 180 => 80.0,
        Some(s) if s <= 360 => 60.0,
        Some(s) if s <= 720 => 40.0,
        Some(s) if s <= 1800 => 20.0,
        _ => 0.0,
    };
    let first = a.prompt(list[0]).at;
    let last_index = *list.last()?;
    let last = a.turns[last_index].end.unwrap_or(a.prompt(last_index).at);
    let minutes = ((last - first).max(0) as f64 / 60_000.0).max(1.0);
    let duration = match minutes {
        m if m < 5.0 => 20.0,
        m if m < 15.0 => 50.0,
        m if m < 60.0 => 90.0,
        m if m < 120.0 => 80.0,
        _ => 60.0,
    };
    let density = (list.len() as f64 / minutes * 10.0 * 50.0).min(100.0);
    let score = (rapid * 0.4 + latency * 0.3 + duration * 0.15 + density * 0.15).round() as u32;
    let label = match score {
        70.. => "深度专注",
        45.. => "较专注",
        25.. => "浅层",
        _ => "碎片化",
    };
    Some((score, label))
}

// ---------- rules ----------

struct Rule {
    id: &'static str,
    group: &'static str,
    title: &'static str,
    threshold: &'static str,
    fix: &'static str,
    example: Option<&'static str>,
}

const RULES: &[Rule] = &[
    Rule { id: "lazy-prompting", group: "prompt", title: "提示过短", threshold: "短于 30 字符（中文 1 字按 2 计）的提示超过 30%，样本多于 10 条", fix: "一句话说清目标、范围和完成标准，避免让 AI 猜。", example: Some("把「修一下」改成：「修复登录页提交后不跳转的问题。只改 LoginForm.tsx，修好后跑 npm test 确认通过。」") },
    Rule { id: "caps-lock", group: "prompt", title: "全大写喊话", threshold: "英文字母九成以上为大写，至少 1 次", fix: "强调用明确的约束句，而不是大写或感叹号。", example: Some("把「DON'T TOUCH THE DB」改成：「不要修改数据库结构，只改前端。」") },
    Rule { id: "frustration-signals", group: "prompt", title: "情绪化追问", threshold: "带「又错」「到底」「!!」等的提示至少 2 次", fix: "情绪升高时先停下，告诉 AI 观察到的错误现象、期望结果和已试过的办法。", example: Some("把「怎么又错了！！」改成：「运行后仍报 TypeError: x is undefined（第 42 行）。期望返回空数组；上次改动只动了 parse 函数。」") },
    Rule { id: "profanity", group: "prompt", title: "提示中有粗话", threshold: "至少 1 次", fix: "粗话不会提升结果，把注意力放回可验证的问题描述。", example: None },
    Rule { id: "low-constraint-usage", group: "prompt", title: "缺少约束", threshold: "40 字符以上的提示中含约束词（只、不要、必须、至少…）的不到 8%，样本至少 30 条", fix: "写清不能动什么、必须保留什么、做到什么程度算完成。", example: Some("补一句：「只改 api 目录；不要新增依赖；保持现有接口不变；完成后列出改动文件。」") },
    Rule { id: "no-spec-structure", group: "prompt", title: "开场缺少结构", threshold: "3 轮以上的对话中，首条提示无分点、标题或「目标/验收」等标签的超过 85%，至少 5 个对话", fix: "多轮任务的第一条用「目标 / 背景 / 约束 / 验收」分点写。", example: Some("目标：给导出功能加 CSV 格式\n背景：现有只支持 xlsx\n约束：不改现有按钮位置\n验收：导出的 CSV 能被 Excel 正确打开") },
    Rule { id: "no-spec-driven-development", group: "prompt", title: "很少按方案文档推进", threshold: "3 轮以上的对话中，开场引用方案/需求文档或使用计划模式的不到 20%，至少 5 个对话", fix: "复杂任务先写或让 AI 起草一份方案文档，确认后再让它按文档实现。", example: None },
    Rule { id: "repeated-prompts", group: "prompt", title: "重复相同的提示", threshold: "同一类提示出现 3 次以上；超过 20 条为高", fix: "把反复使用的提示存进模板库或做成技能，下次直接复用。", example: None },
    Rule { id: "verbose-output", group: "prompt", title: "短问题换来超长回答", threshold: "200 字符以内的提示得到单次超过 5000 个输出 token 的占比超过 10%，样本多于 10 条", fix: "需要简答时说明长度或格式，例如「三句话以内」「只给命令」。", example: None },
    Rule { id: "verbose-prompt-no-compression", group: "prompt", title: "长提示里客套话多", threshold: "800 字符以上且有 2 个以上「麻烦/帮我/一下/就是」等虚词的超过 20%，次数超过 15", fix: "长提示删掉客套和口头语，保留事实、约束和验收标准。", example: None },
    Rule { id: "no-file-context", group: "prompt", title: "很少给出文件上下文", threshold: "既没附文件、也没提到路径或文件名的提示超过 70%，样本多于 10 条", fix: "点名相关文件或附上文件，AI 就不用自己猜在哪里改。", example: Some("补一句：「相关代码在 src/coach/CoachView.tsx 的 Trend 组件。」") },
    Rule { id: "excessive-file-context", group: "prompt", title: "一次塞入过多文件", threshold: "单条提示附 30 个以上文件，至少 10 次", fix: "只附和本次改动直接相关的文件，其余让 AI 按需搜索。", example: None },
    Rule { id: "agent-mode-for-asks", group: "prompt", title: "简单问答占用了智能体", threshold: "80 字符以内、没调用工具也没改文件的提示超过 15%，次数多于 10", fix: "纯问答用侧边对话或更轻的模型，智能体留给需要读写文件的任务。", example: None },
    Rule { id: "context-engineering-gaps", group: "prompt", title: "上下文工程有缺口", threshold: "提示至少 30 条；子代理、技能、MCP 工具、文件引用（≥10%）、说明文件（≥5%）中缺 2 项及以上；缺 4 项为高", fix: "按缺口补齐：写 AGENTS.md 说明项目约定，把重复流程做成技能，大任务交给子代理。", example: None },
    Rule { id: "low-markdown-ratio", group: "prompt", title: "代码多、文档少", threshold: "AI 写入 100 行以上代码的项目中，Markdown 行数不到代码的 5%", fix: "让 AI 在实现后同步更新 README 或设计说明，下次对话可直接引用。", example: None },
    Rule { id: "abandon-sessions", group: "hygiene", title: "单轮即弃的对话多", threshold: "只有 1 轮的对话超过 40%，对话多于 10 个", fix: "相关的小问题放在同一个对话里追问，或在新对话开头写清上下文。", example: None },
    Rule { id: "mega-sessions", group: "hygiene", title: "超长对话", threshold: "单个对话 50 轮以上", fix: "一个对话聚焦一个目标；完成阶段后让 AI 写交接摘要，再开新对话。", example: None },
    Rule { id: "high-cancellation", group: "hygiene", title: "频繁中断回答", threshold: "被中断的轮次超过 15%，至少 10 轮", fix: "多次打断说明开始时信息不足；先把目标和限制说完整再发送。", example: None },
    Rule { id: "late-night-coding", group: "hygiene", title: "深夜工作", threshold: "0–4 点发出的提示超过 10 条", fix: "深夜判断力下降，复杂改动留到白天并让 AI 先列计划。", example: None },
    Rule { id: "weekend-overwork", group: "hygiene", title: "周末工作偏多", threshold: "周末提示超过 25% 且多于 20 条", fix: "注意休息节奏，周末适合整理文档和复盘而非大改。", example: None },
    Rule { id: "slow-responses", group: "hygiene", title: "首字响应慢", threshold: "首个 token 超过 30 秒的轮次多于 5 次", fix: "考虑换更快的模型或降低推理档位，长上下文先压缩。", example: None },
    Rule { id: "runaway-agent-loops", group: "hygiene", title: "智能体陷入长循环", threshold: "单轮调用 40 个以上工具，至少 3 次（ZCode 智能体按 40 调整，原规则为 15）", fix: "给出明确的停止条件和验收命令，让 AI 卡住时先汇报而不是反复尝试。", example: Some("补一句：「如果两次尝试仍失败，停止并告诉我卡在哪里。」") },
    Rule { id: "broken-flow-state", group: "hygiene", title: "专注被打断", threshold: "3 轮以上的对话中，心流得分为浅层或碎片化的超过 60%，至少 5 个；超过 80% 为高", fix: "一次只推进一个任务，减少在多个对话间来回切换。", example: None },
    Rule { id: "copy-paste-blindness", group: "review", title: "大段代码未要求验证", threshold: "AI 写入 50 行以上代码后，既没有运行命令验证，后续提示也没提测试/检查，至少 3 个对话", fix: "代码生成后让 AI 运行测试或自查，并亲自看关键改动。", example: Some("「改完后运行 npm test，并列出你没覆盖到的边界情况。」") },
    Rule { id: "speed-accept", group: "review", title: "秒接受大段改动", threshold: "AI 写入 20 行以上后 15 秒内就发下一条，至少 5 次", fix: "大改动先看 diff 或让 AI 总结改了什么，再继续。", example: None },
    Rule { id: "vibe-coding", group: "review", title: "凭感觉写代码", threshold: "对话写入 100 行以上代码、提示不超过 5 条且首条无结构，至少 3 个对话", fix: "先写验收标准和约束，再让 AI 实现。", example: None },
    Rule { id: "tunnel-vision", group: "review", title: "长期只盯一个项目", threshold: "至少 3 个项目时，最多的项目占 95% 以上提示且不少于 50 条", fix: "定期抽时间整理其他项目的待办，避免遗忘。", example: None },
    Rule { id: "yolo-mode", group: "review", title: "几乎全程自动执行", threshold: "自动执行（yolo）模式的回复超过 90%，至少 15 次", fix: "涉及删除、部署或数据库的任务切到需要确认的模式。", example: None },
    Rule { id: "model-overreliance", group: "tools", title: "过度依赖单一模型", threshold: "最常用模型超过 80% 且用过的模型少于 3 个，回复多于 10 次", fix: "简单任务试试更快更便宜的模型，难题再用强模型。", example: None },
    Rule { id: "reasoning-effort-overuse", group: "tools", title: "推理档位偏高", threshold: "high/max/xhigh 档超过 50%，已知档位的提示多于 20 条", fix: "日常改动用中低档，复杂设计或排错再提高。", example: None },
    Rule { id: "premium-waste", group: "tools", title: "简单问题用了高推理档", threshold: "50 字符以内、没产生代码却用 high 以上档位的提示多于 10 条（ZCode 无模型价位分级，按推理档位判断）", fix: "简短问答临时降低推理档位。", example: None },
    Rule { id: "cache-hit-starvation", group: "tools", title: "缓存命中率低", threshold: "输入 5000 token 以上的回复多于 20 次，缓存读取不到 10%", fix: "保持对话前段稳定、少改系统提示，长对话更容易命中缓存。", example: None },
    Rule { id: "mcp-tool-bloat", group: "tools", title: "单个对话用的工具过多", threshold: "单个对话用了 40 种以上工具，至少 3 个对话", fix: "停用不相关的 MCP 服务，工具越少，选择越准。", example: None },
    Rule { id: "no-plan-mode", group: "tools", title: "没用过计划模式", threshold: "提示至少 30 条、三成以上会动手改，却从未进入计划模式", fix: "多文件或不熟悉的改动，先让 AI 进入计划模式给方案。", example: None },
    Rule { id: "no-skills", group: "tools", title: "没用过技能", threshold: "提示多于 50 条且从未调用技能", fix: "把反复出现的流程写成技能，下次一句话触发。", example: None },
    Rule { id: "no-custom-instructions", group: "tools", title: "很少带项目说明文件", threshold: "提示多于 20 条，带 AGENTS.md/CLAUDE.md 的对话不到 5%", fix: "在项目根目录写 AGENTS.md，记录约定、命令和禁区。", example: None },
    Rule { id: "compaction-storms", group: "context", title: "上下文反复压缩", threshold: "单个对话压缩 4 次以上", fix: "长任务分阶段，阶段结束让 AI 写摘要后开新对话。", example: None },
    Rule { id: "context-overflow", group: "context", title: "上下文溢出", threshold: "出现超出上下文或输出被截断的轮次", fix: "缩小一次处理的范围，避免整段粘贴大文件或长日志。", example: None },
    Rule { id: "runaway-context-growth", group: "context", title: "上下文持续膨胀", threshold: "8 轮以上的对话，末轮输入比首轮增长 80% 以上且超过 5 万 token", fix: "及时开新对话，只带上必要的摘要和文件。", example: None },
];

/// Upstream rules that ZCode's session store cannot evaluate.
const UNSUPPORTED: &[(&str, &str, &str, &str)] = &[
    (
        "instruction-bloat",
        "prompt",
        "说明文件过长",
        "会话库里无法单独取出说明文件的大小",
    ),
    (
        "session-drift",
        "hygiene",
        "对话主题漂移",
        "没有工作类型分类数据",
    ),
    (
        "auto-approve-terminal",
        "review",
        "终端命令自动批准",
        "ZCode 没有逐条记录命令的批准方式，相近情况见「几乎全程自动执行」",
    ),
    (
        "no-devcontainer",
        "review",
        "没有隔离环境",
        "会话库没有容器或沙箱信息",
    ),
    (
        "no-language-exploration",
        "review",
        "很久没接触新语言",
        "需要至少 4 周的按周统计，复盘窗口最长 30 天",
    ),
    (
        "agentic-no-tools",
        "tools",
        "智能体没用工具",
        "ZCode 每轮都是智能体模式，已并入「简单问答占用了智能体」",
    ),
    (
        "auto-avoidance",
        "tools",
        "不用自动选模型",
        "ZCode 没有自动选模型的记录",
    ),
    (
        "no-slash-commands",
        "tools",
        "很少用斜杠命令",
        "会话库没有记录斜杠命令",
    ),
    (
        "premium-for-lookup-questions",
        "tools",
        "强模型查简单资料",
        "没有模型价位分级，相近情况见「简单问题用了高推理档」",
    ),
];

const GROUPS: &[(&str, &str)] = &[
    ("prompt", "提示词质量"),
    ("hygiene", "会话习惯"),
    ("review", "代码把关"),
    ("tools", "工具与模型"),
    ("context", "上下文管理"),
];

fn rule(id: &str) -> &'static Rule {
    RULES.iter().find(|r| r.id == id).expect("known rule")
}

enum Outcome {
    Triggered {
        high: bool,
        metric: String,
        evidence: Vec<Evidence>,
    },
    Passed(String),
    Insufficient(String),
}

fn finding(id: &'static str, outcome: Outcome) -> Finding {
    let rule = rule(id);
    let base_severity = match rule.group {
        "context" | "review" => "medium",
        _ => "low",
    };
    let (status, severity, metric, evidence) = match outcome {
        Outcome::Triggered {
            high,
            metric,
            evidence,
        } => (
            "triggered",
            if high {
                "high"
            } else if base_severity == "low" && evidence.len() >= 3 {
                "medium"
            } else {
                base_severity
            },
            metric,
            evidence,
        ),
        Outcome::Passed(metric) => ("passed", "none", metric, Vec::new()),
        Outcome::Insufficient(metric) => ("insufficient", "none", metric, Vec::new()),
    };
    Finding {
        id,
        group: rule.group,
        title: rule.title,
        status,
        severity,
        metric,
        threshold: rule.threshold,
        fix: rule.fix,
        example: rule.example,
        evidence,
    }
}

fn rate_rule(
    id: &'static str,
    label: &str,
    hits: &[usize],
    total: u64,
    limit: f64,
    min_total: u64,
    a: &Analysis,
) -> Finding {
    let share = ratio(hits.len() as u64, total);
    let metric = format!("{label} {}/{}（{}）", hits.len(), total, pct(share));
    if total < min_total {
        return finding(id, Outcome::Insufficient(metric));
    }
    if share > limit {
        finding(
            id,
            Outcome::Triggered {
                high: share > limit * 2.0,
                metric,
                evidence: a.evidence(hits.iter().copied()),
            },
        )
    } else {
        finding(id, Outcome::Passed(metric))
    }
}

fn count_rule(id: &'static str, label: &str, hits: &[usize], min: usize, a: &Analysis) -> Finding {
    let metric = format!("{label} {} 次", hits.len());
    if hits.len() >= min {
        finding(
            id,
            Outcome::Triggered {
                high: hits.len() >= min * 4,
                metric,
                evidence: a.evidence(hits.iter().copied()),
            },
        )
    } else {
        finding(id, Outcome::Passed(metric))
    }
}

fn evaluate(a: &Analysis, clusters: &[(String, Vec<usize>)], usage: &UsageStats) -> Vec<Finding> {
    let data = a.data;
    let n = data.prompts.len() as u64;
    let all: Vec<usize> = (0..data.prompts.len()).collect();
    let mut out = Vec::new();
    let pick = |f: &dyn Fn(usize) -> bool| -> Vec<usize> {
        all.iter().copied().filter(|&i| f(i)).collect()
    };
    let eff = |i: usize| effective_len(&data.prompts[i].text);

    let lazy = pick(&|i| {
        let e = eff(i);
        e > 0 && e < 30
    });
    out.push(rate_rule("lazy-prompting", "短提示", &lazy, n, 0.3, 11, a));
    out.push(count_rule(
        "caps-lock",
        "全大写",
        &pick(&|i| eff(i) >= 10 && is_shouting(&data.prompts[i].text)),
        1,
        a,
    ));
    out.push(count_rule(
        "frustration-signals",
        "情绪化提示",
        &pick(&|i| is_frustrated(&data.prompts[i].text)),
        2,
        a,
    ));
    out.push(count_rule(
        "profanity",
        "含粗话",
        &pick(&|i| is_profane(&data.prompts[i].text)),
        1,
        a,
    ));

    let substantial = pick(&|i| eff(i) >= 40);
    let constrained = substantial
        .iter()
        .filter(|&&i| has_constraint(&data.prompts[i].text))
        .count() as u64;
    {
        let share = ratio(constrained, substantial.len() as u64);
        let metric = format!(
            "含约束 {}/{}（{}）",
            constrained,
            substantial.len(),
            pct(share)
        );
        out.push(if substantial.len() < 30 {
            finding("low-constraint-usage", Outcome::Insufficient(metric))
        } else if share < 0.08 {
            let missing: Vec<usize> = substantial
                .iter()
                .copied()
                .filter(|&i| !has_constraint(&data.prompts[i].text))
                .collect();
            finding(
                "low-constraint-usage",
                Outcome::Triggered {
                    high: share < 0.03,
                    metric,
                    evidence: a.evidence(missing),
                },
            )
        } else {
            finding("low-constraint-usage", Outcome::Passed(metric))
        });
    }

    let multi: Vec<usize> = (0..data.sessions.len())
        .filter(|&s| a.by_session[s].len() >= 3)
        .collect();
    {
        let unstructured: Vec<usize> = multi
            .iter()
            .copied()
            .filter(|&s| !is_structured(&a.prompt(a.by_session[s][0]).text))
            .collect();
        let share = ratio(unstructured.len() as u64, multi.len() as u64);
        let metric = format!(
            "首条无结构 {}/{}（{}）",
            unstructured.len(),
            multi.len(),
            pct(share)
        );
        out.push(if multi.len() < 5 {
            finding("no-spec-structure", Outcome::Insufficient(metric))
        } else if share > 0.85 {
            finding(
                "no-spec-structure",
                Outcome::Triggered {
                    high: share > 0.95,
                    metric,
                    evidence: a.session_evidence(unstructured),
                },
            )
        } else {
            finding("no-spec-structure", Outcome::Passed(metric))
        });
        let planned = |s: usize| {
            mentions_spec(&a.prompt(a.by_session[s][0]).text)
                || data.replies.iter().any(|r| r.session == s && r.plan)
                || data
                    .tools
                    .iter()
                    .any(|t| t.session == s && t.name.ends_with("planmode"))
        };
        let spec = multi.iter().filter(|&&s| planned(s)).count() as u64;
        let share = ratio(spec, multi.len() as u64);
        let metric = format!("按方案推进 {}/{}（{}）", spec, multi.len(), pct(share));
        out.push(if multi.len() < 5 {
            finding("no-spec-driven-development", Outcome::Insufficient(metric))
        } else if share < 0.2 {
            let missing: Vec<usize> = multi.iter().copied().filter(|&s| !planned(s)).collect();
            finding(
                "no-spec-driven-development",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: a.session_evidence(missing),
                },
            )
        } else {
            finding("no-spec-driven-development", Outcome::Passed(metric))
        });
    }

    {
        let repeated: Vec<usize> = clusters
            .iter()
            .flat_map(|(_, list)| list.iter().copied())
            .collect();
        let metric = format!("{} 类重复提示，共 {} 条", clusters.len(), repeated.len());
        out.push(if clusters.is_empty() {
            finding("repeated-prompts", Outcome::Passed(metric))
        } else {
            finding(
                "repeated-prompts",
                Outcome::Triggered {
                    high: repeated.len() > 20,
                    metric,
                    evidence: a.evidence(clusters.iter().filter_map(|(_, l)| l.last().copied())),
                },
            )
        });
    }

    let short_known = pick(&|i| {
        let e = eff(i);
        e > 0 && e < 200 && a.turns[i].end.is_some()
    });
    let verbose = short_known
        .iter()
        .copied()
        .filter(|&i| a.turns[i].max_output > 5000)
        .collect::<Vec<_>>();
    out.push(rate_rule(
        "verbose-output",
        "超长回答",
        &verbose,
        short_known.len() as u64,
        0.1,
        11,
        a,
    ));

    let long = pick(&|i| eff(i) >= 800);
    let padded: Vec<usize> = long
        .iter()
        .copied()
        .filter(|&i| filler_count(&data.prompts[i].text) >= 2)
        .collect();
    {
        let share = ratio(padded.len() as u64, long.len() as u64);
        let metric = format!(
            "客套较多的长提示 {}/{}（{}）",
            padded.len(),
            long.len(),
            pct(share)
        );
        out.push(if padded.len() > 15 && share > 0.2 {
            finding(
                "verbose-prompt-no-compression",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: a.evidence(padded),
                },
            )
        } else {
            finding("verbose-prompt-no-compression", Outcome::Passed(metric))
        });
    }

    let no_context = pick(&|i| {
        data.prompts[i].files == 0
            && !mentions_files(&data.prompts[i].text)
            && a.turns[i].added == 0
    });
    out.push(rate_rule(
        "no-file-context",
        "没给文件上下文",
        &no_context,
        n,
        0.7,
        11,
        a,
    ));
    out.push(count_rule(
        "excessive-file-context",
        "附 30 个以上文件",
        &pick(&|i| data.prompts[i].files >= 30),
        10,
        a,
    ));
    let asks = pick(&|i| {
        let e = eff(i);
        e > 0 && e < 80 && a.turns[i].tools == 0 && !a.turns[i].cancelled
    });
    {
        let share = ratio(asks.len() as u64, n);
        let metric = format!("简单问答 {}/{}（{}）", asks.len(), n, pct(share));
        out.push(if asks.len() > 10 && share > 0.15 {
            finding(
                "agent-mode-for-asks",
                Outcome::Triggered {
                    high: share > 0.4,
                    metric,
                    evidence: a.evidence(asks),
                },
            )
        } else {
            finding("agent-mode-for-asks", Outcome::Passed(metric))
        });
    }

    let used = |f: &dyn Fn(&str) -> bool| data.tools.iter().any(|t| f(&t.name));
    let sessions_with_instructions = data.instructions.iter().filter(|&&b| b).count() as u64;
    let instruction_share = ratio(sessions_with_instructions, data.sessions.len() as u64);
    {
        let file_refs =
            pick(&|i| data.prompts[i].files > 0 || mentions_files(&data.prompts[i].text)).len()
                as u64;
        let mut gaps = Vec::new();
        if !used(&|n| n == "agent" || n == "task") {
            gaps.push("子代理");
        }
        if !used(&|n| n == "skill") {
            gaps.push("技能");
        }
        if !used(&|n| n.starts_with("mcp__") || n.starts_with("mcp_")) {
            gaps.push("MCP 工具");
        }
        if ratio(file_refs, n) < 0.1 {
            gaps.push("文件引用");
        }
        if instruction_share < 0.05 {
            gaps.push("说明文件");
        }
        let metric = if gaps.is_empty() {
            "五项都有使用".to_owned()
        } else {
            format!("缺少：{}", gaps.join("、"))
        };
        out.push(if n < 30 {
            finding("context-engineering-gaps", Outcome::Insufficient(metric))
        } else if gaps.len() >= 2 {
            finding(
                "context-engineering-gaps",
                Outcome::Triggered {
                    high: gaps.len() >= 4,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("context-engineering-gaps", Outcome::Passed(metric))
        });
    }

    {
        let mut per_project: BTreeMap<&str, (u64, u64)> = BTreeMap::new();
        for tool in &data.tools {
            let Some(ext) = tool.file.as_deref().and_then(extension) else {
                continue;
            };
            let entry = per_project
                .entry(data.sessions[tool.session].project.as_str())
                .or_default();
            if ext == "md" || ext == "mdx" {
                entry.0 += tool.added
            } else if CODE_EXT.contains(&ext.as_str()) {
                entry.1 += tool.added
            }
        }
        let eligible: Vec<_> = per_project
            .values()
            .filter(|(_, code)| *code >= 100)
            .collect();
        let low = eligible
            .iter()
            .filter(|(md, code)| (*md as f64) < *code as f64 * 0.05)
            .count();
        let (md, code) = eligible
            .iter()
            .fold((0, 0), |acc, (m, c)| (acc.0 + m, acc.1 + c));
        let metric = format!("{} 个项目文档偏少；文档 {} 行 / 代码 {} 行", low, md, code);
        out.push(if eligible.is_empty() {
            finding("low-markdown-ratio", Outcome::Insufficient(metric))
        } else if low > 0 {
            finding(
                "low-markdown-ratio",
                Outcome::Triggered {
                    high: (md as f64) < code as f64 * 0.02,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("low-markdown-ratio", Outcome::Passed(metric))
        });
    }

    // Session hygiene
    let session_count = data.sessions.len() as u64;
    {
        let single: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| a.by_session[s].len() == 1)
            .collect();
        let share = ratio(single.len() as u64, session_count);
        let metric = format!(
            "单轮对话 {}/{}（{}）",
            single.len(),
            session_count,
            pct(share)
        );
        out.push(if session_count <= 10 {
            finding("abandon-sessions", Outcome::Insufficient(metric))
        } else if share > 0.4 {
            finding(
                "abandon-sessions",
                Outcome::Triggered {
                    high: share > 0.7,
                    metric,
                    evidence: a.session_evidence(single),
                },
            )
        } else {
            finding("abandon-sessions", Outcome::Passed(metric))
        });
        let mega: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| a.by_session[s].len() >= 50)
            .collect();
        let metric = format!("50 轮以上的对话 {} 个", mega.len());
        out.push(if mega.is_empty() {
            finding("mega-sessions", Outcome::Passed(metric))
        } else {
            finding(
                "mega-sessions",
                Outcome::Triggered {
                    high: mega.len() >= 3,
                    metric,
                    evidence: a.session_evidence(mega),
                },
            )
        });
    }
    {
        let tracked: Vec<usize> = pick(&|i| a.turns[i].end.is_some() || a.turns[i].cancelled);
        let cancelled: Vec<usize> = tracked
            .iter()
            .copied()
            .filter(|&i| a.turns[i].cancelled)
            .collect();
        out.push(rate_rule(
            "high-cancellation",
            "被中断",
            &cancelled,
            tracked.len() as u64,
            0.15,
            10,
            a,
        ));
    }
    let hour = |i: usize| local_time(data.prompts[i].at).map(|t| t.hour());
    let late = pick(&|i| hour(i).is_some_and(|h| h <= 4));
    out.push(count_rule(
        "late-night-coding",
        "0–4 点的提示",
        &late,
        11,
        a,
    ));
    {
        let weekend = pick(&|i| {
            local_time(data.prompts[i].at).is_some_and(|t| t.weekday().number_from_monday() >= 6)
        });
        let share = ratio(weekend.len() as u64, n);
        let metric = format!("周末提示 {}/{}（{}）", weekend.len(), n, pct(share));
        out.push(if weekend.len() > 20 && share > 0.25 {
            finding(
                "weekend-overwork",
                Outcome::Triggered {
                    high: share > 0.4,
                    metric,
                    evidence: a.evidence(weekend),
                },
            )
        } else {
            finding("weekend-overwork", Outcome::Passed(metric))
        });
    }
    {
        let measured = pick(&|i| a.turns[i].first_token.is_some());
        let slow: Vec<usize> = measured
            .iter()
            .copied()
            .filter(|&i| a.turns[i].first_token.unwrap_or(0) > 30_000)
            .collect();
        let metric = format!("首字超过 30 秒 {}/{} 轮", slow.len(), measured.len());
        out.push(if measured.is_empty() {
            finding("slow-responses", Outcome::Insufficient(metric))
        } else if slow.len() > 5 {
            finding(
                "slow-responses",
                Outcome::Triggered {
                    high: slow.len() > 20,
                    metric,
                    evidence: a.evidence(slow),
                },
            )
        } else {
            finding("slow-responses", Outcome::Passed(metric))
        });
    }
    out.push(count_rule(
        "runaway-agent-loops",
        "单轮 40 个以上工具",
        &pick(&|i| a.turns[i].tools >= 40),
        3,
        a,
    ));
    {
        let scored: Vec<(usize, u32)> = multi
            .iter()
            .filter_map(|&s| flow_score(a, s).map(|(score, _)| (s, score)))
            .collect();
        let low: Vec<usize> = scored
            .iter()
            .filter(|(_, score)| *score < 45)
            .map(|(s, _)| *s)
            .collect();
        let share = ratio(low.len() as u64, scored.len() as u64);
        let metric = format!(
            "浅层或碎片化 {}/{}（{}）",
            low.len(),
            scored.len(),
            pct(share)
        );
        out.push(if scored.len() < 5 {
            finding("broken-flow-state", Outcome::Insufficient(metric))
        } else if share > 0.6 {
            finding(
                "broken-flow-state",
                Outcome::Triggered {
                    high: share > 0.8,
                    metric,
                    evidence: a.session_evidence(low),
                },
            )
        } else {
            finding("broken-flow-state", Outcome::Passed(metric))
        });
    }

    // Code review
    {
        let blind: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| {
                let list = &a.by_session[s];
                if list.len() < 2 {
                    return false;
                }
                let Some(pos) = list.iter().position(|&i| a.turns[i].added >= 50) else {
                    return false;
                };
                // ZCode agents often test on their own; a later shell run counts as verification.
                let since = a.prompt(list[pos]).at;
                let ran_checks = data.tools.iter().any(|t| {
                    t.session == s
                        && t.at > since
                        && matches!(t.name.as_str(), "bash" | "powershell")
                });
                !ran_checks
                    && !list[pos + 1..]
                        .iter()
                        .any(|&i| asks_verification(&a.prompt(i).text))
                    && !asks_verification(&a.prompt(list[pos]).text)
            })
            .collect();
        let metric = format!("未要求验证的对话 {} 个", blind.len());
        out.push(if blind.len() >= 3 {
            finding(
                "copy-paste-blindness",
                Outcome::Triggered {
                    high: blind.len() >= 10,
                    metric,
                    evidence: a.session_evidence(blind),
                },
            )
        } else {
            finding("copy-paste-blindness", Outcome::Passed(metric))
        });
    }
    out.push(count_rule(
        "speed-accept",
        "大段改动后 15 秒内继续",
        &pick(&|i| {
            a.turns[i].added >= 20
                && a.turn_gap_after(i)
                    .is_some_and(|g| (0..=15_000).contains(&g))
        }),
        5,
        a,
    ));
    {
        let vibe: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| {
                let list = &a.by_session[s];
                !list.is_empty()
                    && list.len() <= 5
                    && list.iter().map(|&i| a.turns[i].added).sum::<u64>() >= 100
                    && !is_structured(&a.prompt(list[0]).text)
            })
            .collect();
        let metric = format!("凭感觉写代码的对话 {} 个", vibe.len());
        out.push(if vibe.len() >= 3 {
            finding(
                "vibe-coding",
                Outcome::Triggered {
                    high: vibe.len() >= 10,
                    metric,
                    evidence: a.session_evidence(vibe),
                },
            )
        } else {
            finding("vibe-coding", Outcome::Passed(metric))
        });
    }
    {
        let mut per_project: BTreeMap<&str, u64> = BTreeMap::new();
        for prompt in &data.prompts {
            *per_project
                .entry(data.sessions[prompt.session].project.as_str())
                .or_default() += 1;
        }
        let top = per_project.values().copied().max().unwrap_or(0);
        let share = ratio(top, n);
        let metric = format!("{} 个项目，最多的占 {}", per_project.len(), pct(share));
        out.push(if per_project.len() < 3 {
            finding("tunnel-vision", Outcome::Insufficient(metric))
        } else if share > 0.95 && top >= 50 {
            finding(
                "tunnel-vision",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("tunnel-vision", Outcome::Passed(metric))
        });
    }
    {
        let yolo = data.replies.iter().filter(|r| r.yolo).count() as u64;
        let total = data.replies.len() as u64;
        let share = ratio(yolo, total);
        let metric = format!("自动执行 {}/{}（{}）", yolo, total, pct(share));
        out.push(if total < 15 {
            finding("yolo-mode", Outcome::Insufficient(metric))
        } else if share > 0.9 {
            finding(
                "yolo-mode",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("yolo-mode", Outcome::Passed(metric))
        });
    }

    // Tools and models
    {
        let total = usage.replies;
        let top = usage.models.first().map(|m| m.replies).unwrap_or(0);
        let share = ratio(top, total);
        let name = usage
            .models
            .first()
            .map(|m| m.name.as_str())
            .unwrap_or("无");
        let metric = format!(
            "{} 占 {}，共用过 {} 个模型",
            name,
            pct(share),
            usage.models.len()
        );
        out.push(if total <= 10 {
            finding("model-overreliance", Outcome::Insufficient(metric))
        } else if share > 0.8 && usage.models.len() < 3 {
            finding(
                "model-overreliance",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("model-overreliance", Outcome::Passed(metric))
        });
    }
    let high_effort = |i: usize| {
        matches!(
            data.prompts[i].variant.as_deref(),
            Some("high" | "max" | "xhigh")
        )
    };
    {
        let known = pick(&|i| {
            data.prompts[i]
                .variant
                .as_deref()
                .is_some_and(|v| !matches!(v, "enabled" | "disabled"))
        });
        let high: Vec<usize> = known.iter().copied().filter(|&i| high_effort(i)).collect();
        out.push(rate_rule(
            "reasoning-effort-overuse",
            "高推理档",
            &high,
            known.len() as u64,
            0.5,
            21,
            a,
        ));
    }
    out.push(count_rule(
        "premium-waste",
        "简单问题用高档",
        &pick(&|i| {
            let e = eff(i);
            e > 0 && e < 50 && a.turns[i].added == 0 && high_effort(i)
        }),
        11,
        a,
    ));
    {
        let big: Vec<&Reply> = data
            .replies
            .iter()
            .filter(|r| r.input.max(r.cache_read) >= 5000)
            .collect();
        let read: u64 = big.iter().map(|r| r.cache_read).sum();
        let base: u64 = big
            .iter()
            .map(|r| r.input.max(r.cache_read) + r.cache_write)
            .sum();
        let share = ratio(read, base);
        let metric = format!("大输入回复 {} 次，缓存读取 {}", big.len(), pct(share));
        out.push(if big.len() <= 20 {
            finding("cache-hit-starvation", Outcome::Insufficient(metric))
        } else if share < 0.1 {
            finding(
                "cache-hit-starvation",
                Outcome::Triggered {
                    high: share < 0.03,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("cache-hit-starvation", Outcome::Passed(metric))
        });
    }
    {
        let bloated: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| {
                data.tools
                    .iter()
                    .filter(|t| t.session == s)
                    .map(|t| t.name.as_str())
                    .collect::<BTreeSet<_>>()
                    .len()
                    > 40
            })
            .collect();
        let metric = format!("工具种类超过 40 的对话 {} 个", bloated.len());
        out.push(if bloated.len() >= 3 {
            finding(
                "mcp-tool-bloat",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: a.session_evidence(bloated),
                },
            )
        } else {
            finding("mcp-tool-bloat", Outcome::Passed(metric))
        });
    }
    {
        let agentic = pick(&|i| a.turns[i].action).len() as u64;
        let planned = data.replies.iter().any(|r| r.plan) || used(&|n| n.ends_with("planmode"));
        let metric = format!(
            "动手改的轮次 {}，计划模式{}",
            pct(ratio(agentic, n)),
            if planned { "用过" } else { "未用过" }
        );
        out.push(if n < 30 {
            finding("no-plan-mode", Outcome::Insufficient(metric))
        } else if !planned && ratio(agentic, n) >= 0.3 {
            finding(
                "no-plan-mode",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("no-plan-mode", Outcome::Passed(metric))
        });
    }
    {
        let skills = data.tools.iter().filter(|t| t.name == "skill").count();
        let metric = format!("技能调用 {} 次", skills);
        out.push(if n <= 50 {
            finding("no-skills", Outcome::Insufficient(metric))
        } else if skills == 0 {
            finding(
                "no-skills",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("no-skills", Outcome::Passed(metric))
        });
    }
    {
        let metric = format!(
            "带说明文件的对话 {}/{}（{}）",
            sessions_with_instructions,
            session_count,
            pct(instruction_share)
        );
        out.push(if n <= 20 {
            finding("no-custom-instructions", Outcome::Insufficient(metric))
        } else if instruction_share < 0.05 {
            finding(
                "no-custom-instructions",
                Outcome::Triggered {
                    high: false,
                    metric,
                    evidence: Vec::new(),
                },
            )
        } else {
            finding("no-custom-instructions", Outcome::Passed(metric))
        });
    }

    // Context management
    {
        let storms: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| data.compactions[s] >= 4)
            .collect();
        let metric = format!(
            "压缩 4 次以上的对话 {} 个，共压缩 {} 次",
            storms.len(),
            usage.compactions
        );
        out.push(if storms.is_empty() {
            finding("compaction-storms", Outcome::Passed(metric))
        } else {
            finding(
                "compaction-storms",
                Outcome::Triggered {
                    high: storms.len() >= 3,
                    metric,
                    evidence: a.session_evidence(storms),
                },
            )
        });
    }
    {
        let overflow = pick(&|i| a.turns[i].exceeded);
        let metric = format!("溢出或截断 {} 轮", overflow.len());
        out.push(if overflow.is_empty() {
            finding("context-overflow", Outcome::Passed(metric))
        } else {
            finding(
                "context-overflow",
                Outcome::Triggered {
                    high: overflow.len() >= 5,
                    metric,
                    evidence: a.evidence(overflow),
                },
            )
        });
    }
    {
        let growing: Vec<usize> = (0..data.sessions.len())
            .filter(|&s| {
                let list = &a.by_session[s];
                if list.len() < 8 {
                    return false;
                }
                let first = list
                    .iter()
                    .map(|&i| a.turns[i].max_input)
                    .find(|&v| v > 0)
                    .unwrap_or(0);
                let last = list
                    .iter()
                    .rev()
                    .map(|&i| a.turns[i].max_input)
                    .find(|&v| v > 0)
                    .unwrap_or(0);
                last >= 50_000 && first > 0 && (last - first.min(last)) as f64 >= last as f64 * 0.8
            })
            .collect();
        let metric = format!("上下文持续膨胀的对话 {} 个", growing.len());
        out.push(if growing.is_empty() {
            finding("runaway-context-growth", Outcome::Passed(metric))
        } else {
            finding(
                "runaway-context-growth",
                Outcome::Triggered {
                    high: growing.len() >= 3,
                    metric,
                    evidence: a.session_evidence(growing),
                },
            )
        });
    }

    for (id, group, title, reason) in UNSUPPORTED {
        out.push(Finding {
            id,
            group,
            title,
            status: "unsupported",
            severity: "none",
            metric: (*reason).to_owned(),
            threshold: "",
            fix: "",
            example: None,
            evidence: Vec::new(),
        });
    }
    out
}

const CODE_EXT: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "mjs", "cjs", "py", "go", "java", "kt", "c", "cc", "cpp", "h",
    "hpp", "cs", "swift", "rb", "php", "vue", "svelte", "css", "scss", "html", "sql", "sh", "ps1",
    "lua", "dart",
];

fn extension(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next()?;
    let (_, ext) = name.rsplit_once('.')?;
    let ext = ext.to_ascii_lowercase();
    (!ext.is_empty() && ext.len() <= 8 && ext.chars().all(|c| c.is_ascii_alphanumeric()))
        .then_some(ext)
}

fn group_scores(findings: &[Finding]) -> Vec<GroupScore> {
    GROUPS
        .iter()
        .map(|&(id, name)| {
            let evaluated: Vec<&Finding> = findings
                .iter()
                .filter(|f| f.group == id && matches!(f.status, "triggered" | "passed"))
                .collect();
            let penalty: u32 = evaluated
                .iter()
                .filter(|f| f.status == "triggered")
                .map(|f| match f.severity {
                    "high" => 25,
                    "medium" => 12,
                    _ => 5,
                })
                .sum();
            GroupScore {
                id,
                name,
                score: 100u32.saturating_sub(penalty),
                triggered: evaluated.iter().filter(|f| f.status == "triggered").count() as u64,
                evaluated: evaluated.len() as u64,
            }
        })
        .collect()
}

// ---------- assembly ----------

fn prompt_stats(a: &Analysis) -> PromptStats {
    let data = a.data;
    let n = data.prompts.len() as u64;
    if n == 0 {
        return PromptStats {
            buckets: bucket_list(&[]),
            curiosity: Curiosity {
                tier: "insufficient",
                ..Default::default()
            },
            ..Default::default()
        };
    }
    let mut lengths: Vec<i64> = data
        .prompts
        .iter()
        .map(|p| p.text.trim().chars().count() as i64)
        .collect();
    let total: i64 = lengths.iter().sum();
    let effs: Vec<usize> = data
        .prompts
        .iter()
        .map(|p| effective_len(&p.text))
        .collect();
    let substantial = effs.iter().filter(|&&e| e >= 40).count() as u64;
    let constrained = data
        .prompts
        .iter()
        .zip(&effs)
        .filter(|(p, e)| **e >= 40 && has_constraint(&p.text))
        .count() as u64;
    let multi: Vec<usize> = (0..data.sessions.len())
        .filter(|&s| a.by_session[s].len() >= 3)
        .collect();
    let structured = multi
        .iter()
        .filter(|&&s| is_structured(&a.prompt(a.by_session[s][0]).text))
        .count() as u64;
    let file_refs = data
        .prompts
        .iter()
        .filter(|p| p.files > 0 || mentions_files(&p.text))
        .count() as u64;
    let (mut inquiry, mut execution, mut other) = (0, 0, 0);
    for (i, prompt) in data.prompts.iter().enumerate() {
        if a.turns[i].action {
            execution += 1;
        } else if is_question(&prompt.text) {
            inquiry += 1;
        } else {
            other += 1;
        }
    }
    let share = ratio(inquiry, n);
    let tier = if n < 50 {
        "insufficient"
    } else if share < 0.05 {
        "little-inquiry"
    } else if share < 0.10 {
        "execution-heavy"
    } else if share <= 0.50 {
        "balanced"
    } else if share <= 0.95 {
        "inquiry-heavy"
    } else {
        "little-execution"
    };
    PromptStats {
        count: n,
        average_chars: (total / n as i64) as u64,
        median_chars: median(&mut lengths).unwrap_or(0) as u64,
        buckets: bucket_list(&effs),
        short_rate: ratio(effs.iter().filter(|&&e| e > 0 && e < 30).count() as u64, n),
        constraint_rate: ratio(constrained, substantial),
        structured_first_rate: ratio(structured, multi.len() as u64),
        multi_turn_sessions: multi.len() as u64,
        file_ref_rate: ratio(file_refs, n),
        per_session: ratio(n, data.sessions.len() as u64),
        curiosity: Curiosity {
            inquiry,
            execution,
            other,
            inquiry_share: share,
            tier,
        },
    }
}

fn bucket_list(effs: &[usize]) -> Vec<Bucket> {
    const EDGES: &[(&str, usize, usize)] = &[
        ("<30", 0, 30),
        ("30–99", 30, 100),
        ("100–299", 100, 300),
        ("300–799", 300, 800),
        ("≥800", 800, usize::MAX),
    ];
    EDGES
        .iter()
        .map(|&(label, lo, hi)| Bucket {
            label,
            count: effs.iter().filter(|&&e| e >= lo && e < hi).count() as u64,
        })
        .collect()
}

fn usage_stats(a: &Analysis) -> UsageStats {
    let data = a.data;
    let mut models: BTreeMap<String, (u64, u64, f64)> = BTreeMap::new();
    let mut stats = UsageStats::default();
    for reply in &data.replies {
        stats.replies += 1;
        stats.input_tokens += reply.input;
        stats.output_tokens += reply.output;
        stats.reasoning_tokens += reply.reasoning;
        stats.cache_read_tokens += reply.cache_read;
        stats.cache_write_tokens += reply.cache_write;
        stats.cost += reply.cost;
        stats.failed_replies += u64::from(reply.failed);
        let entry = models
            .entry(reply.model.clone().unwrap_or_else(|| "未知".into()))
            .or_default();
        entry.0 += 1;
        entry.1 += reply.input.max(reply.cache_read) + reply.output;
        entry.2 += reply.cost;
    }
    let base: u64 = data
        .replies
        .iter()
        .map(|r| r.input.max(r.cache_read) + r.cache_write)
        .sum();
    stats.cache_rate = ratio(stats.cache_read_tokens, base);
    let mut models: Vec<ModelShare> = models
        .into_iter()
        .map(|(name, (replies, tokens, cost))| ModelShare {
            name: clip(&name, 64),
            replies,
            tokens,
            cost,
        })
        .collect();
    models.sort_by(|a, b| b.replies.cmp(&a.replies).then_with(|| a.name.cmp(&b.name)));
    models.truncate(12);
    stats.models = models;
    stats.compactions = data.compactions.iter().sum();
    stats.context_exceeded = a.turns.iter().filter(|t| t.exceeded).count() as u64;
    stats.tool_calls = data.tools.len() as u64;
    stats.tool_errors = data.tools.iter().filter(|t| t.error).count() as u64;
    stats.tool_error_rate = ratio(stats.tool_errors, stats.tool_calls);
    let mut errors: BTreeMap<&str, u64> = BTreeMap::new();
    for tool in data.tools.iter().filter(|t| t.error) {
        *errors.entry(tool.name.as_str()).or_default() += 1;
    }
    let mut errors: Vec<NamedCount> = errors
        .into_iter()
        .map(|(name, count)| NamedCount {
            name: name.to_owned(),
            count,
        })
        .collect();
    errors.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    errors.truncate(8);
    stats.error_tools = errors;
    stats.cancelled_turns = a.turns.iter().filter(|t| t.cancelled).count() as u64;
    let mut first: Vec<i64> = a.turns.iter().filter_map(|t| t.first_token).collect();
    stats.median_first_token_ms = median(&mut first).map(|v| v.max(0) as u64);
    let mut durations: Vec<i64> = data
        .prompts
        .iter()
        .zip(&a.turns)
        .filter_map(|(p, t)| t.end.map(|e| e - p.at))
        .filter(|d| *d >= 0)
        .collect();
    stats.median_turn_ms = median(&mut durations).map(|v| v as u64);
    stats
}

fn rhythm_stats(a: &Analysis, now: DateTime<Local>) -> RhythmStats {
    let data = a.data;
    let mut hours = vec![0; 24];
    let mut weekdays = vec![0; 7];
    let mut by_day: BTreeMap<chrono::NaiveDate, Vec<i64>> = BTreeMap::new();
    let (mut late, mut weekend) = (0, 0);
    for prompt in &data.prompts {
        let Some(t) = local_time(prompt.at) else {
            continue;
        };
        hours[t.hour() as usize] += 1;
        let weekday = t.weekday().num_days_from_monday() as usize;
        weekdays[weekday] += 1;
        late += u64::from(t.hour() >= 22 || t.hour() < 5);
        weekend += u64::from(weekday >= 5);
        by_day.entry(t.date_naive()).or_default().push(prompt.at);
    }
    let mut work_ms = 0;
    for times in by_day.values_mut() {
        times.sort_unstable();
        let mut start = times[0];
        let mut last = times[0];
        for &t in &times[1..] {
            if t - last > 15 * 60_000 {
                work_ms += last - start + 5 * 60_000;
                start = t;
            }
            last = t;
        }
        work_ms += last - start + 5 * 60_000;
    }
    let today = now.date_naive();
    let mut day = if by_day.contains_key(&today) {
        Some(today)
    } else {
        today.checked_sub_days(Days::new(1))
    };
    let mut streak = 0;
    while let Some(d) = day.filter(|d| by_day.contains_key(d)) {
        streak += 1;
        day = d.checked_sub_days(Days::new(1));
    }
    let mut flows: Vec<FlowView> = (0..data.sessions.len())
        .filter_map(|s| {
            let (score, label) = flow_score(a, s)?;
            let session = &data.sessions[s];
            Some(FlowView {
                conversation: session.conversation.clone(),
                project: session.project.clone(),
                title: clip(&session.title, 60),
                score,
                label,
                prompts: a.by_session[s].len() as u64,
            })
        })
        .collect();
    let flow_average = (!flows.is_empty())
        .then(|| flows.iter().map(|f| f.score as f64).sum::<f64>() / flows.len() as f64);
    flows.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| b.prompts.cmp(&a.prompts))
    });
    let n = data.prompts.len() as u64;
    RhythmStats {
        hours,
        weekdays,
        active_days: by_day.len() as u64,
        work_hours: (work_ms as f64 / 3_600_000.0 * 10.0).round() / 10.0,
        streak,
        late_night_share: ratio(late, n),
        weekend_share: ratio(weekend, n),
        flow_average,
        flows,
        mega_sessions: a.by_session.iter().filter(|l| l.len() >= 50).count() as u64,
        abandoned_sessions: a.by_session.iter().filter(|l| l.len() == 1).count() as u64,
    }
}

fn output_stats(data: &Data) -> OutputStats {
    let mut stats = OutputStats::default();
    let mut files = BTreeSet::new();
    let mut languages: BTreeMap<String, u64> = BTreeMap::new();
    let (mut markdown, mut code) = (0u64, 0u64);
    for tool in data
        .tools
        .iter()
        .filter(|t| t.added > 0 || t.removed > 0 || t.file.is_some())
    {
        stats.added += tool.added;
        stats.removed += tool.removed;
        if tool.write {
            stats.writes += 1
        } else {
            stats.edits += 1
        }
        if let Some(file) = &tool.file {
            files.insert(file.to_lowercase());
            let ext = extension(file).unwrap_or_else(|| "其他".into());
            if ext == "md" || ext == "mdx" {
                markdown += tool.added
            } else if CODE_EXT.contains(&ext.as_str()) {
                code += tool.added
            }
            *languages.entry(ext).or_default() += tool.added;
        }
    }
    stats.net = stats.added as i64 - stats.removed as i64;
    stats.files = files.len() as u64;
    let mut languages: Vec<NamedCount> = languages
        .into_iter()
        .map(|(name, count)| NamedCount { name, count })
        .collect();
    languages.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.name.cmp(&b.name)));
    languages.truncate(10);
    stats.languages = languages;
    stats.markdown_share = ratio(markdown, markdown + code);
    stats
}

fn clusters(data: &Data) -> Vec<(String, Vec<usize>)> {
    let mut groups: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, prompt) in data.prompts.iter().enumerate() {
        if let Some(key) = fingerprint(&prompt.text) {
            groups.entry(key).or_default().push(i);
        }
    }
    let mut list: Vec<(String, Vec<usize>)> =
        groups.into_iter().filter(|(_, l)| l.len() >= 3).collect();
    list.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));
    list.truncate(200);
    list
}

fn cluster_views(data: &Data, groups: &[(String, Vec<usize>)]) -> Vec<Cluster> {
    groups
        .iter()
        .take(30)
        .map(|(key, list)| {
            let canonical = list
                .iter()
                .map(|&i| &data.prompts[i].text)
                .filter(|t| t.trim().chars().count() >= 20)
                .min_by_key(|t| t.trim().chars().count())
                .unwrap_or(&data.prompts[list[0]].text);
            Cluster {
                id: format!("{:x}", Sha256::digest(key.as_bytes()))[..16].to_owned(),
                count: list.len() as u64,
                sessions: list
                    .iter()
                    .map(|&i| data.prompts[i].session)
                    .collect::<BTreeSet<_>>()
                    .len() as u64,
                excerpt: clip(canonical, EXCERPT),
                saved_minutes: list.len() as u64 * 2,
            }
        })
        .collect()
}

fn turn_views(a: &Analysis, groups: &[(String, Vec<usize>)]) -> Vec<TurnView> {
    let repeated: BTreeSet<usize> = groups
        .iter()
        .flat_map(|(_, list)| list.iter().skip(1).copied())
        .collect();
    let mut out = Vec::new();
    for list in &a.by_session {
        for (pos, &i) in list.iter().enumerate() {
            let prompt = a.prompt(i);
            let turn = &a.turns[i];
            let text = &prompt.text;
            let eff = effective_len(text);
            let mut flags = Vec::new();
            let mut flag = |cond: bool, code, label, tip| {
                if cond {
                    flags.push(TurnFlag { code, label, tip });
                }
            };
            flag(
                pos == 0 && list.len() >= 3 && !is_structured(text),
                "unstructured-start",
                "开场缺少结构",
                "多轮任务的首条用「目标 / 约束 / 验收」分点写，后面少返工。",
            );
            flag(
                eff > 0 && eff < 30,
                "short",
                "过短",
                "补上要改的对象、范围和完成标准。",
            );
            flag(
                eff >= 80 && !has_constraint(text),
                "no-constraint",
                "缺少约束",
                "加一句不能动什么、必须保留什么。",
            );
            flag(
                is_frustrated(text),
                "frustration",
                "情绪化",
                "改为描述看到的错误、期望结果和已尝试过的办法。",
            );
            flag(
                is_shouting(text) || is_profane(text),
                "tone",
                "语气过重",
                "用明确的约束代替大写或粗话。",
            );
            flag(
                turn.cancelled,
                "cancelled",
                "被中断",
                "如果是因为方向不对，下一条先说清楚哪里不对。",
            );
            flag(
                turn.tools >= 40,
                "long-loop",
                "工具调用过多",
                "给出停止条件，例如「两次失败就停下汇报」。",
            );
            flag(
                turn.added >= 20
                    && a.turn_gap_after(i)
                        .is_some_and(|g| (0..=15_000).contains(&g)),
                "speed-accept",
                "秒接受",
                "大段改动先看一眼 diff 或让 AI 总结改动。",
            );
            flag(
                matches!(prompt.variant.as_deref(), Some("high" | "max" | "xhigh"))
                    && eff < 50
                    && turn.added == 0,
                "high-effort",
                "高推理档问小事",
                "简单问题可以降低推理档位。",
            );
            flag(
                eff < 200 && turn.max_output > 5000,
                "verbose-output",
                "回答过长",
                "说明需要的长度或格式。",
            );
            flag(
                turn.exceeded,
                "overflow",
                "上下文溢出",
                "缩小范围或开新对话，只带摘要。",
            );
            flag(
                repeated.contains(&i),
                "repeated",
                "重复提示",
                "这类提示可以存进模板库。",
            );
            flag(
                local_time(prompt.at).is_some_and(|t| t.hour() <= 4),
                "late",
                "深夜",
                "复杂改动留到白天。",
            );
            out.push(TurnView {
                index: pos as u64 + 1,
                at: prompt.at,
                excerpt: clip(text, 400),
                chars: text.trim().chars().count() as u64,
                tools: turn.tools,
                lines: turn.added,
                output_tokens: turn.output,
                elapsed_ms: turn.end.map(|e| e - prompt.at),
                flags,
            });
        }
    }
    out
}

pub(crate) struct Loaded {
    pub insights: CoachInsights,
}

pub(crate) fn compute<Tz: TimeZone>(
    path: &Path,
    now: DateTime<Tz>,
    days: u32,
    project: Option<String>,
    conversation: Option<String>,
) -> Result<Loaded, CoachError> {
    validate_request(days, project.as_deref(), conversation.as_deref())?;
    let mut conn = open_database(path)?;
    let tx = conn.transaction().map_err(database_error)?;
    let sessions = scoped_sessions(
        &tx,
        path,
        &now,
        days,
        project.as_deref(),
        conversation.as_deref(),
    )?;
    let data = load(&tx, sessions, now.timestamp_millis())?;
    tx.commit().map_err(database_error)?;

    let analysis = analyze(&data);
    let groups = clusters(&data);
    let usage = usage_stats(&analysis);
    let findings = evaluate(&analysis, &groups, &usage);
    let insights = CoachInsights {
        days,
        project,
        sessions: data.sessions.len() as u64,
        prompts: prompt_stats(&analysis),
        rhythm: rhythm_stats(&analysis, now.with_timezone(&Local)),
        output: output_stats(&data),
        clusters: cluster_views(&data, &groups),
        groups: group_scores(&findings),
        turns: if conversation.is_some() {
            turn_views(&analysis, &groups)
        } else {
            Vec::new()
        },
        conversation,
        findings,
        usage,
    };
    Ok(Loaded { insights })
}

pub fn insights(
    db_path: &std::path::Path,
    days: u32,
    project: Option<String>,
    conversation: Option<String>,
) -> Result<CoachInsights, CoachError> {
    validate_request(days, project.as_deref(), conversation.as_deref())?;
    compute(db_path, Local::now(), days, project, conversation).map(|loaded| loaded.insights)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::FixedOffset;
    use std::fs;

    const SCHEMA: &str = "
        CREATE TABLE session (
            id TEXT PRIMARY KEY, directory TEXT NOT NULL, task_type TEXT NOT NULL,
            parent_id TEXT, time_created INTEGER NOT NULL, time_deleted INTEGER, title TEXT,
            time_updated INTEGER NOT NULL
        );
        CREATE TABLE session_task_link (child_session_id TEXT UNIQUE);
        CREATE TABLE message (id TEXT PRIMARY KEY, session_id TEXT, time_created INTEGER, data TEXT);
        CREATE TABLE part (id TEXT PRIMARY KEY, message_id TEXT, session_id TEXT, time_created INTEGER, data TEXT);
        CREATE TABLE turn_usage (
            session_id TEXT, turn_id TEXT, user_message_id TEXT, status TEXT, started_at INTEGER,
            cancelled_by_user INTEGER, context_exceeded INTEGER, duration_ms INTEGER, time_to_first_token_ms INTEGER
        );
    ";

    struct Fixture {
        _dir: tempfile::TempDir,
        path: std::path::PathBuf,
        conn: Connection,
        seq: u32,
    }

    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(8 * 3600)
            .unwrap()
            .with_ymd_and_hms(2026, 11, 18, 21, 0, 0)
            .single()
            .unwrap()
    }

    fn at(hours_ago: i64) -> i64 {
        now().timestamp_millis() - hours_ago * 3_600_000
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().join("cli").join("db");
            fs::create_dir_all(&root).unwrap();
            let path = root.join("db.sqlite");
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(SCHEMA).unwrap();
            Self {
                _dir: dir,
                path,
                conn,
                seq: 0,
            }
        }

        fn id(&mut self) -> String {
            self.seq += 1;
            format!("x{:05}", self.seq)
        }

        fn session(&self, id: &str, dir: &str, created: i64) {
            self.conn
                .execute(
                    "INSERT INTO session VALUES (?1, ?2, 'interactive', NULL, ?3, NULL, ?4, ?3)",
                    params![id, dir, created, format!("对话 {id}")],
                )
                .unwrap();
        }

        fn prompt(&mut self, session: &str, time: i64, text: &str) -> String {
            let id = self.id();
            self.conn
                .execute(
                    "INSERT INTO message VALUES (?1, ?2, ?3, ?4)",
                    params![id, session, time, r#"{"role":"user","model":{"variant":"high"},"semantics":{"kind":"user_prompt"}}"#],
                )
                .unwrap();
            let part = self.id();
            self.conn
                .execute(
                    "INSERT INTO part VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        part,
                        id,
                        session,
                        time,
                        serde_json::json!({"type":"text","text":text}).to_string()
                    ],
                )
                .unwrap();
            id
        }

        fn synthetic(&mut self, session: &str, time: i64, text: &str) {
            let id = self.id();
            self.conn
                .execute(
                    "INSERT INTO message VALUES (?1, ?2, ?3, ?4)",
                    params![id, session, time, r#"{"role":"user","visibility":"model-only","synthetic":true,"semantics":{"kind":"system_reminder"}}"#],
                )
                .unwrap();
            let part = self.id();
            self.conn
                .execute(
                    "INSERT INTO part VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        part,
                        id,
                        session,
                        time,
                        serde_json::json!({"type":"text","text":text,"synthetic":true}).to_string()
                    ],
                )
                .unwrap();
        }

        fn reply(
            &mut self,
            session: &str,
            time: i64,
            done: i64,
            output: u64,
            model: &str,
        ) -> String {
            let id = self.id();
            let data = serde_json::json!({
                "role":"assistant","time":{"created":time,"completed":done},"modelId":model,"mode":"yolo",
                "tokens":{"input":8000,"output":output,"reasoning":10,"cache":{"read":6000,"write":0}},"cost":0.01,"finish":"stop"
            });
            self.conn
                .execute(
                    "INSERT INTO message VALUES (?1, ?2, ?3, ?4)",
                    params![id, session, time, data.to_string()],
                )
                .unwrap();
            id
        }

        fn tool(
            &mut self,
            session: &str,
            message: &str,
            time: i64,
            tool: &str,
            input: serde_json::Value,
            status: &str,
        ) {
            let id = self.id();
            let data = serde_json::json!({"type":"tool","tool":tool,"state":{"status":status,"input":input,"output":"private tool output"}});
            self.conn
                .execute(
                    "INSERT INTO part VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![id, message, session, time, data.to_string()],
                )
                .unwrap();
        }
    }

    #[test]
    fn prompts_skip_synthetic_context_and_turns_collect_work() {
        let mut f = Fixture::new();
        f.session("s1", r"G:\work\Alpha", at(5));
        let first = f.prompt(
            "s1",
            at(5),
            "修复登录页。只改 LoginForm.tsx，不要动接口，完成后运行 npm test。",
        );
        f.synthetic("s1", at(5) + 1, "AGENTS.md 内容 sk-abcdefghijklmnopqrstuv");
        let reply = f.reply("s1", at(5) + 1000, at(5) + 60_000, 300, "model-a");
        f.tool(
            "s1",
            &reply,
            at(5) + 2000,
            "Edit",
            serde_json::json!({"file_path":"C:/x/a.ts","old_string":"a","new_string":"a\nb\nc"}),
            "completed",
        );
        f.tool(
            "s1",
            &reply,
            at(5) + 3000,
            "Bash",
            serde_json::json!({"command":"npm test"}),
            "error",
        );
        f.prompt("s1", at(5) + 70_000, "继续");
        f.conn
            .execute(
                "INSERT INTO turn_usage VALUES ('s1','t1',?1,'cancelled',?2,1,0,5000,40000)",
                params![first, at(5)],
            )
            .unwrap();

        let loaded = compute(&f.path, now(), 7, None, None).unwrap();
        let ins = &loaded.insights;
        assert_eq!(ins.prompts.count, 2);
        assert_eq!(ins.usage.tool_calls, 2);
        assert_eq!(ins.usage.tool_errors, 1);
        assert_eq!(ins.usage.cancelled_turns, 1);
        assert_eq!(ins.output.added, 3);
        assert_eq!(ins.output.removed, 1);
        assert_eq!(ins.output.files, 1);
        assert_eq!(ins.usage.models[0].name, "model-a");
        let instructions = ins
            .findings
            .iter()
            .find(|f| f.id == "no-custom-instructions")
            .unwrap();
        assert!(instructions.metric.contains("1/1"));
        let payload = serde_json::to_string(ins).unwrap();
        for private in [
            "private tool output",
            "sk-abcdefghijklmnopqrstuv",
            "AGENTS.md 内容",
            "G:\\\\work",
        ] {
            assert!(!payload.contains(private), "{private}");
        }
        assert_eq!(ins.findings.len(), RULES.len() + UNSUPPORTED.len());
        assert_eq!(ins.groups.len(), 5);
    }

    #[test]
    fn rules_fire_at_thresholds_with_evidence() {
        let mut f = Fixture::new();
        for s in 0..12 {
            let sid = format!("s{s}");
            f.session(&sid, &format!("/p/proj{}", s % 3), at(100 - s));
            f.prompt(&sid, at(100 - s), "修一下");
        }
        let loaded = compute(&f.path, now(), 7, None, None).unwrap();
        let get = |id: &str| {
            loaded
                .insights
                .findings
                .iter()
                .find(|f| f.id == id)
                .unwrap()
                .clone()
        };
        let lazy = get("lazy-prompting");
        assert_eq!(lazy.status, "triggered");
        assert!(!lazy.evidence.is_empty() && lazy.evidence.len() <= 3);
        assert_eq!(get("abandon-sessions").status, "triggered");
        assert_eq!(get("repeated-prompts").status, "passed");
        assert_eq!(get("low-constraint-usage").status, "insufficient");
        assert_eq!(get("no-slash-commands").status, "unsupported");
    }

    #[test]
    fn repeated_prompts_cluster_and_conversation_turns_are_flagged() {
        let mut f = Fixture::new();
        f.session("s1", "/p/a", at(10));
        for k in 0..4 {
            f.prompt(
                "s1",
                at(10) + k * 600_000,
                &format!("帮我检查一下这个项目的构建日志，第 {k} 次"),
            );
        }
        f.prompt("s1", at(9), "到底怎么回事？？还是不行");
        let base = compute(&f.path, now(), 7, None, None).unwrap();
        assert_eq!(base.insights.clusters.len(), 1);
        assert_eq!(base.insights.clusters[0].count, 4);
        let project = crate::db::display_id("project", "name:a");
        let conv = crate::db::display_id("conversation", "s1");
        let one = compute(&f.path, now(), 7, Some(project), Some(conv)).unwrap();
        assert_eq!(one.insights.turns.len(), 5);
        assert!(one.insights.turns[0]
            .flags
            .iter()
            .any(|f| f.code == "unstructured-start"));
        assert!(one.insights.turns[2]
            .flags
            .iter()
            .any(|f| f.code == "repeated"));
        assert!(one.insights.turns[4]
            .flags
            .iter()
            .any(|f| f.code == "frustration"));
    }

    #[test]
    fn masking_hides_common_secrets() {
        let text = "key sk-abcdefghijklmnopqrstuvwx token: abc12345 mail a.b@example.com C:\\Users\\alice\\x Bearer abcdefghijklmnop";
        let masked = mask_secrets(text);
        for secret in [
            "sk-abcdefghijklmnopqrstuvwx",
            "abc12345",
            "a.b@example.com",
            "alice",
            "abcdefghijklmnop",
        ] {
            assert!(!masked.contains(secret), "{secret} in {masked}");
        }
        assert_eq!(effective_len("修复ab"), 6);
        assert!(clip(&"字".repeat(200), 10).ends_with('…'));
    }

    #[test]
    fn missing_message_table_is_incompatible() {
        let f = Fixture::new();
        f.conn.execute_batch("DROP TABLE message;").unwrap();
        f.session("s1", "/p/a", at(1));
        assert_eq!(
            compute(&f.path, now(), 7, None, None).err(),
            Some(CoachError::DatabaseIncompatible)
        );
    }
}

#[cfg(test)]
mod live {
    use super::*;

    #[test]
    #[ignore = "reads the live ZCode database; prints only counts"]
    fn live_insights_smoke() {
        let started = std::time::Instant::now();
        let loaded = compute(
            &crate::db::database_path().unwrap(),
            Local::now(),
            30,
            None,
            None,
        )
        .unwrap();
        let ins = &loaded.insights;
        let triggered: Vec<&str> = ins
            .findings
            .iter()
            .filter(|f| f.status == "triggered")
            .map(|f| f.id)
            .collect();
        let states = ins
            .findings
            .iter()
            .fold(BTreeMap::<&str, u32>::new(), |mut m, f| {
                *m.entry(f.status).or_default() += 1;
                m
            });
        println!(
            "ms={} sessions={} prompts={} replies={} tools={} errors={} added={} clusters={} states={:?} triggered={:?} groups={:?}",
            started.elapsed().as_millis(), ins.sessions, ins.prompts.count, ins.usage.replies, ins.usage.tool_calls,
            ins.usage.tool_errors, ins.output.added, ins.clusters.len(), states, triggered,
            ins.groups.iter().map(|g| (g.id, g.score)).collect::<Vec<_>>()
        );
        for f in ins.findings.iter().filter(|f| f.status != "unsupported") {
            println!("RULE {} {} {} | {}", f.status, f.severity, f.id, f.metric);
        }
        println!("PROMPTS short={:.2} constraint={:.2} structured={:.2} fileref={:.2} curiosity={:?}/{:?}/{:?} {}",
            ins.prompts.short_rate, ins.prompts.constraint_rate, ins.prompts.structured_first_rate, ins.prompts.file_ref_rate,
            ins.prompts.curiosity.inquiry, ins.prompts.curiosity.execution, ins.prompts.curiosity.other, ins.prompts.curiosity.tier);
        println!("RHYTHM days={} hours={} streak={} late={:.2} weekend={:.2} flow={:?} median_turn={:?} ttft={:?}",
            ins.rhythm.active_days, ins.rhythm.work_hours, ins.rhythm.streak, ins.rhythm.late_night_share, ins.rhythm.weekend_share,
            ins.rhythm.flow_average, ins.usage.median_turn_ms, ins.usage.median_first_token_ms);
        assert_eq!(ins.findings.len(), RULES.len() + UNSUPPORTED.len());
    }
}
