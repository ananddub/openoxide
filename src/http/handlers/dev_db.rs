//! Dev SQLite Studio. Compiled into debug builds only, so release builds have no route to it.

use std::time::Instant;

use axum::extract::Path;
use laravel::auth::Authenticated;
use laravel::db::{self, AssertSqlSafe, Row};
use laravel::http::Json;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use crate::models::User;

const MAX_PER_PAGE: u64 = 500;
const MAX_QUERY_ROWS: usize = 1000;
const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

#[laravel::query]
pub struct TableQuery {
    pub page: Option<u64>,
    pub per_page: Option<u64>,
    pub sort: Option<String>,
    pub dir: Option<String>,
    pub search: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RunQuery {
    #[validate(required, max_length(100000))]
    pub sql: String,
}

#[derive(Serialize)]
struct TableSummary {
    name: String,
    kind: String,
    rows: i64,
}

#[derive(Serialize)]
struct Column {
    cid: i64,
    name: String,
    r#type: String,
    notnull: bool,
    default: Option<String>,
    pk: i64,
}

#[derive(Serialize)]
struct Index {
    name: String,
    unique: bool,
    origin: String,
    columns: Vec<String>,
}

#[derive(Serialize)]
struct ForeignKey {
    from: String,
    table: String,
    to: Option<String>,
}

fn quote(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

/// Cells have no fixed type in SQLite, so try each storage class in turn.
fn cell(row: &Row, index: usize) -> Value {
    if let Ok(value) = row.try_get::<Option<i64>>(index) {
        return match value {
            None => Value::Null,
            Some(n) if n.abs() > MAX_SAFE_INTEGER => Value::String(n.to_string()),
            Some(n) => json!(n),
        };
    }
    if let Ok(value) = row.try_get::<Option<f64>>(index) {
        return value.map_or(Value::Null, |n| json!(n));
    }
    if let Ok(value) = row.try_get::<Option<String>>(index) {
        return value.map_or(Value::Null, Value::String);
    }
    match row.try_get::<Option<Vec<u8>>>(index) {
        Ok(Some(bytes)) => {
            let preview: String = bytes.iter().take(32).map(|b| format!("{b:02x}")).collect();
            json!({ "blob": preview, "size": bytes.len() })
        }
        _ => Value::Null,
    }
}

fn grid(rows: &[Row]) -> (Vec<String>, Vec<Vec<Value>>) {
    let columns = rows
        .first()
        .map(|row| row.column_names().into_iter().map(str::to_owned).collect())
        .unwrap_or_default();
    let data = rows
        .iter()
        .map(|row| (0..row.len()).map(|index| cell(row, index)).collect())
        .collect();
    (columns, data)
}

async fn table_exists(name: &str) -> laravel::Result<bool> {
    let found = db::default_connection()?
        .query("SELECT 1 FROM sqlite_master WHERE type IN ('table', 'view') AND name = ? AND name NOT LIKE 'sqlite_%'")
        .bind(name.to_owned())
        .select_one()
        .await?;
    Ok(found.is_some())
}

async fn columns(name: &str) -> laravel::Result<Vec<Column>> {
    let rows = db::default_connection()?
        .query("SELECT cid, name, type, \"notnull\", dflt_value, pk FROM pragma_table_info(?) ORDER BY cid")
        .bind(name.to_owned())
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok(Column {
                cid: row.try_get(0)?,
                name: row.try_get(1)?,
                r#type: row.try_get(2)?,
                notnull: row.try_get::<i64>(3)? != 0,
                default: row.try_get(4)?,
                pk: row.try_get(5)?,
            })
        })
        .collect()
}

async fn indexes(name: &str) -> laravel::Result<Vec<Index>> {
    let connection = db::default_connection()?;
    let rows = connection
        .query("SELECT name, \"unique\", origin FROM pragma_index_list(?) ORDER BY seq")
        .bind(name.to_owned())
        .select()
        .await?;
    let mut indexes = Vec::new();
    for row in &rows {
        let index_name: String = row.try_get(0)?;
        let members = connection
            .query("SELECT name FROM pragma_index_info(?) ORDER BY seqno")
            .bind(index_name.clone())
            .select()
            .await?;
        indexes.push(Index {
            unique: row.try_get::<i64>(1)? != 0,
            origin: row.try_get(2)?,
            columns: members
                .iter()
                .map(|member| member.try_get::<Option<String>>(0).map(Option::unwrap_or_default))
                .collect::<laravel::Result<_>>()?,
            name: index_name,
        });
    }
    Ok(indexes)
}

async fn foreign_keys(name: &str) -> laravel::Result<Vec<ForeignKey>> {
    let rows = db::default_connection()?
        .query("SELECT \"from\", \"table\", \"to\" FROM pragma_foreign_key_list(?) ORDER BY id, seq")
        .bind(name.to_owned())
        .select()
        .await?;
    rows.iter()
        .map(|row| {
            Ok(ForeignKey {
                from: row.try_get(0)?,
                table: row.try_get(1)?,
                to: row.try_get(2)?,
            })
        })
        .collect()
}

pub async fn index(Authenticated(_user): Authenticated<User>) -> laravel::Result<Page> {
    let connection = db::default_connection()?;
    let entries = connection
        .query(
            "SELECT name, type FROM sqlite_master WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite_%' \
             ORDER BY name",
        )
        .select()
        .await?;

    let mut tables = Vec::with_capacity(entries.len());
    for entry in &entries {
        let name: String = entry.try_get(0)?;
        let rows = connection
            .query(AssertSqlSafe(format!("SELECT COUNT(*) FROM {}", quote(&name))))
            .scalar::<i64>()
            .await
            .unwrap_or(None)
            .unwrap_or(0);
        tables.push(TableSummary {
            name,
            kind: entry.try_get(1)?,
            rows,
        });
    }

    let size_bytes = connection
        .query("SELECT page_count * page_size FROM pragma_page_count(), pragma_page_size()")
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
    let version = connection
        .query("SELECT sqlite_version()")
        .scalar::<String>()
        .await?
        .unwrap_or_default();

    Ok(inertia::render(
        "DevDb",
        props! { tables => tables, sizeBytes => size_bytes, sqliteVersion => version },
    ))
}

pub async fn show(
    Authenticated(_user): Authenticated<User>,
    Path(name): Path<String>,
    Query(query): Query<TableQuery>,
) -> laravel::Result<Json<Value>> {
    if !table_exists(&name).await? {
        return Err(laravel::abort(404));
    }
    let columns = columns(&name).await?;
    let table = quote(&name);

    let mut filter = String::new();
    let mut patterns = Vec::new();
    if let Some(term) = query.search.as_deref().map(str::trim).filter(|term| !term.is_empty()) {
        let pattern = format!(
            "%{}%",
            term.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
        );
        let clauses: Vec<String> = columns
            .iter()
            .take(60)
            .map(|column| format!("CAST({} AS TEXT) LIKE ? ESCAPE '\\'", quote(&column.name)))
            .collect();
        if !clauses.is_empty() {
            filter = format!(" WHERE {}", clauses.join(" OR "));
            patterns = vec![pattern; clauses.len()];
        }
    }

    // Only a name that is really a column of this table is ever interpolated.
    let order = query
        .sort
        .as_deref()
        .and_then(|sort| columns.iter().find(|column| column.name == sort))
        .map(|column| {
            let direction = if query.dir.as_deref() == Some("desc") {
                "DESC"
            } else {
                "ASC"
            };
            format!(" ORDER BY {} {direction}", quote(&column.name))
        })
        .unwrap_or_default();

    let per_page = query.per_page.unwrap_or(50).clamp(1, MAX_PER_PAGE);
    let page = query.page.unwrap_or(1).max(1);
    let connection = db::default_connection()?;

    let mut count = connection.query(AssertSqlSafe(format!("SELECT COUNT(*) FROM {table}{filter}")));
    for pattern in &patterns {
        count = count.bind(pattern.clone());
    }
    let total = count.scalar::<i64>().await?.unwrap_or(0);

    let mut select = connection.query(AssertSqlSafe(format!(
        "SELECT * FROM {table}{filter}{order} LIMIT ? OFFSET ?"
    )));
    for pattern in &patterns {
        select = select.bind(pattern.clone());
    }
    let rows = select
        .bind(per_page as i64)
        .bind(((page - 1) * per_page) as i64)
        .select()
        .await?;
    let (_, data) = grid(&rows);

    let ddl = connection
        .query("SELECT sql FROM sqlite_master WHERE name = ?")
        .bind(name.clone())
        .scalar::<Option<String>>()
        .await?
        .flatten();

    Ok(Json(json!({
        "name": name,
        "columns": columns,
        "indexes": indexes(&name).await?,
        "foreignKeys": foreign_keys(&name).await?,
        "ddl": ddl,
        "rows": data,
        "total": total,
        "page": page,
        "perPage": per_page,
    })))
}

pub async fn query(
    Authenticated(_user): Authenticated<User>,
    Valid(body): Valid<RunQuery>,
) -> laravel::Result<Json<Value>> {
    let sql = body.sql.trim().trim_end_matches(';').to_owned();
    let keyword = sql.split_whitespace().next().unwrap_or_default().to_ascii_lowercase();
    let returns_rows = matches!(keyword.as_str(), "select" | "with" | "pragma" | "explain" | "values")
        || sql.to_ascii_lowercase().contains(" returning ");

    let started = Instant::now();
    let connection = db::default_connection()?;
    let outcome =
        if returns_rows {
            connection.query(AssertSqlSafe(sql)).select().await.map(|rows| {
                let truncated = rows.len() > MAX_QUERY_ROWS;
                let (columns, data) = grid(&rows[..rows.len().min(MAX_QUERY_ROWS)]);
                json!({ "kind": "rows", "columns": columns, "rows": data, "truncated": truncated })
            })
        } else {
            connection.query(AssertSqlSafe(sql)).statement().await.map(
                |result| json!({ "kind": "statement", "affected": result.rows_affected(), "columns": [], "rows": [] }),
            )
        };

    // A failing statement is a normal outcome in a SQL console, not a server error.
    let mut payload = match outcome {
        Ok(payload) => payload,
        Err(error) => json!({ "kind": "error", "error": error.to_string(), "columns": [], "rows": [] }),
    };
    payload["elapsedMs"] = json!(started.elapsed().as_secs_f64() * 1000.0);
    Ok(Json(payload))
}
