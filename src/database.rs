use redis::aio::MultiplexedConnection;
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DatabaseChoice {
    pub index: u32,
    pub keys: Option<u64>,
}

impl std::fmt::Display for DatabaseChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.keys {
            Some(keys) => write!(f, "DB {} ({keys})", self.index),
            None => write!(f, "DB {} (?)", self.index),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct DatabaseCatalog {
    pub total_databases: Option<u32>,
    pub key_counts: BTreeMap<u32, u64>,
    pub counts_complete: bool,
    pub notice: Option<String>,
}

impl DatabaseCatalog {
    pub fn choice(&self, index: u32) -> DatabaseChoice {
        DatabaseChoice {
            index,
            keys: self
                .key_counts
                .get(&index)
                .copied()
                .or_else(|| self.counts_complete.then_some(0)),
        }
    }

    pub fn choices(&self, current: u32) -> Vec<DatabaseChoice> {
        let mut indexes: BTreeSet<u32> = self.key_counts.keys().copied().collect();
        // Avoid constructing a huge menu. Every DB remains reachable by its number.
        if let Some(count) = self.total_databases.filter(|count| *count <= 4096) {
            indexes.extend(0..count);
        }
        indexes.insert(current);
        indexes
            .into_iter()
            .map(|index| self.choice(index))
            .collect()
    }
}

pub fn parse_keyspace(info: &str) -> Result<BTreeMap<u32, u64>, String> {
    let mut counts = BTreeMap::new();
    for line in info.lines().map(str::trim) {
        let Some((name, fields)) = line.split_once(':') else {
            continue;
        };
        let Some(index) = name
            .strip_prefix("db")
            .and_then(|value| value.parse::<u32>().ok())
        else {
            continue;
        };
        let count = fields
            .split(',')
            .find_map(|field| field.strip_prefix("keys="))
            .and_then(|value| value.parse::<u64>().ok())
            .ok_or_else(|| format!("DB {index}의 키 개수 응답을 해석하지 못했습니다."))?;
        counts.insert(index, count);
    }
    Ok(counts)
}

async fn select_valid(connection: &mut MultiplexedConnection, index: u32) -> Result<bool, String> {
    match redis::cmd("SELECT")
        .arg(index)
        .query_async::<()>(connection)
        .await
    {
        Ok(()) => Ok(true),
        Err(error)
            if error
                .to_string()
                .to_ascii_lowercase()
                .contains("db index is out of range") =>
        {
            Ok(false)
        }
        Err(error) => Err(error.to_string()),
    }
}

async fn discover_count(
    connection: &mut MultiplexedConnection,
    current: u32,
) -> Result<u32, String> {
    let mut lower = current;
    let mut upper = current
        .checked_add(1)
        .ok_or("DB 범위를 자동 확인할 수 없습니다.")?
        .max(1);
    while select_valid(connection, upper).await? {
        lower = upper;
        upper = upper
            .checked_mul(2)
            .ok_or("DB 범위를 자동 확인할 수 없습니다.")?;
    }
    while upper - lower > 1 {
        let middle = lower + (upper - lower) / 2;
        if select_valid(connection, middle).await? {
            lower = middle;
        } else {
            upper = middle;
        }
    }
    Ok(upper)
}

pub async fn query(
    client: &redis::Client,
    current: u32,
    known_count: Option<u32>,
) -> Result<DatabaseCatalog, String> {
    tokio::time::timeout(Duration::from_secs(10), async {
        let config = redis::AsyncConnectionConfig::new()
            .set_connection_timeout(Some(Duration::from_secs(5)))
            .set_response_timeout(Some(Duration::from_secs(8)));
        // SELECT probes only touch this short-lived connection, never the workspace connection.
        let mut connection = client
            .get_multiplexed_async_connection_with_config(&config)
            .await
            .map_err(|error| error.to_string())?;
        let mut catalog = DatabaseCatalog::default();
        let mut notices = Vec::new();
        match redis::cmd("INFO")
            .arg("keyspace")
            .query_async::<String>(&mut connection)
            .await
        {
            Ok(info) => match parse_keyspace(&info) {
                Ok(counts) => {
                    catalog.key_counts = counts;
                    catalog.counts_complete = true;
                }
                Err(error) => notices.push(error),
            },
            Err(error) => notices.push(format!("DB별 개수 조회 실패: {error}")),
        }
        match redis::cmd("DBSIZE")
            .query_async::<u64>(&mut connection)
            .await
        {
            Ok(count) => {
                catalog.key_counts.insert(current, count);
            }
            Err(error) if !catalog.counts_complete => {
                notices.push(format!("현재 DB 개수 조회 실패: {error}"))
            }
            Err(_) => {}
        }
        catalog.total_databases = known_count.filter(|count| current < *count);
        if catalog.total_databases.is_none() {
            match discover_count(&mut connection, current).await {
                Ok(count) => catalog.total_databases = Some(count),
                Err(error) => notices.push(format!(
                    "전체 DB 범위 확인 실패: {error}. DB 번호로 직접 이동할 수 있습니다."
                )),
            }
        }
        if !notices.is_empty() {
            catalog.notice = Some(notices.join("\n"));
        }
        Ok(catalog)
    })
    .await
    .map_err(|_| {
        "DB 목록 조회 시간이 초과되었습니다. DB 번호로 직접 이동할 수 있습니다.".to_string()
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_high_database_indexes_and_ignores_extra_fields() {
        let counts = parse_keyspace("# Keyspace\r\ndb0:keys=2,expires=0,avg_ttl=0\r\ndb31:expires=1,keys=45,subexpiry=0\r\n").unwrap();
        assert_eq!(counts[&0], 2);
        assert_eq!(counts[&31], 45);
        assert!(parse_keyspace("db3:keys=bad").is_err());
    }

    #[test]
    fn includes_empty_databases_above_fifteen_and_keeps_unknown_counts_honest() {
        let catalog = DatabaseCatalog {
            total_databases: Some(32),
            counts_complete: true,
            key_counts: BTreeMap::from([(31, 7)]),
            notice: None,
        };
        let choices = catalog.choices(0);
        assert_eq!(choices.len(), 32);
        assert_eq!(choices[20].to_string(), "DB 20 (0)");
        assert_eq!(choices[31].to_string(), "DB 31 (7)");
        assert_eq!(
            DatabaseCatalog::default().choice(20).to_string(),
            "DB 20 (?)"
        );
        let huge = DatabaseCatalog {
            total_databases: Some(1_000_000),
            ..Default::default()
        };
        assert_eq!(huge.choices(999_999).len(), 1);
    }
}
