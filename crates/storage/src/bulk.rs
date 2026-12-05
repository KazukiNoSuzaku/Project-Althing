//! Bulk inserts for seeding and imports.
//!
//! Rows go through the writer actor like every other write, as multi-row
//! `INSERT` statements (hundreds of rows per statement, one transaction per
//! call), which is one to two orders of magnitude faster than row-by-row.

use crate::{Db, StorageError};

/// A value for one column of a bulk-inserted row.
#[derive(Debug, Clone)]
pub enum SqlValue {
    Text(String),
    Int(i64),
    Null,
}

impl From<String> for SqlValue {
    fn from(value: String) -> Self {
        Self::Text(value)
    }
}

impl From<&str> for SqlValue {
    fn from(value: &str) -> Self {
        Self::Text(value.to_owned())
    }
}

impl From<i64> for SqlValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl<T: Into<SqlValue>> From<Option<T>> for SqlValue {
    fn from(value: Option<T>) -> Self {
        value.map_or(Self::Null, Into::into)
    }
}

/// SQLite's default limit on bound parameters per statement.
const MAX_PARAMS: usize = 32_766;
const MAX_ROWS_PER_STATEMENT: usize = 500;

impl Db {
    /// Inserts `rows` into `table` in a single transaction. Every row must
    /// have one value per column. Rows that violate a unique constraint are
    /// skipped (`INSERT OR IGNORE`). Returns the number of rows inserted.
    pub async fn bulk_insert(
        &self,
        table: &'static str,
        columns: &'static [&'static str],
        rows: Vec<Vec<SqlValue>>,
    ) -> Result<u64, StorageError> {
        if rows.is_empty() {
            return Ok(0);
        }
        let per_statement = (MAX_PARAMS / columns.len()).min(MAX_ROWS_PER_STATEMENT);
        let row_placeholder = format!("({})", vec!["?"; columns.len()].join(", "));
        let prefix = format!(
            "INSERT OR IGNORE INTO {table} ({}) VALUES ",
            columns.join(", ")
        );

        self.writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    let mut inserted = 0;
                    for chunk in rows.chunks(per_statement) {
                        let sql = format!(
                            "{prefix}{}",
                            vec![row_placeholder.as_str(); chunk.len()].join(", ")
                        );
                        let mut query = sqlx::query(&sql);
                        for value in chunk.iter().flatten() {
                            query = match value {
                                SqlValue::Text(text) => query.bind(text.as_str()),
                                SqlValue::Int(number) => query.bind(*number),
                                SqlValue::Null => query.bind(None::<String>),
                            };
                        }
                        inserted += query.execute(&mut *conn).await?.rows_affected();
                    }
                    Ok(inserted)
                })
            })
            .await
    }

    /// Runs a `SELECT COUNT(*) …` style query on the read pool.
    pub async fn count(&self, sql: &str) -> Result<i64, StorageError> {
        Ok(sqlx::query_scalar(sql).fetch_one(self.read()).await?)
    }

    /// Runs a statement that returns nothing (e.g. `ANALYZE`) on the writer.
    pub async fn execute_on_writer(&self, sql: &'static str) -> Result<(), StorageError> {
        self.writer()
            .transaction(move |conn| {
                Box::pin(async move {
                    sqlx::query(sql).execute(&mut *conn).await?;
                    Ok(())
                })
            })
            .await
    }
}
