use crate::model::*;
use redis::{IntoConnectionInfo, aio::MultiplexedConnection};
#[cfg(test)]
use std::sync::{Arc, Mutex};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone)]
pub enum Backend {
    Disconnected,
    #[cfg(test)]
    Demo(Arc<Mutex<BTreeMap<String, DemoValue>>>),
    Live {
        client: Box<redis::Client>,
        connection: MultiplexedConnection,
    },
}

impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Disconnected => "Backend::Disconnected",
            #[cfg(test)]
            Self::Demo(_) => "Backend::Demo",
            Self::Live { .. } => "Backend::Live",
        })
    }
}

#[derive(Debug, Clone)]
#[cfg(test)]
pub struct DemoValue {
    data: Data,
    expires: Option<SystemTime>,
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Backend {
    #[cfg(test)]
    pub fn demo() -> Self {
        let mut values = BTreeMap::new();
        let mut add = |key: &str, data: Data, ttl: Option<u64>| {
            values.insert(
                key.to_owned(),
                DemoValue {
                    data,
                    expires: ttl.map(|s| SystemTime::now() + Duration::from_secs(s)),
                },
            );
        };
        add("user:1001", Data::String("{\n  \"id\": 1001,\n  \"name\": \"홍길동\",\n  \"email\": \"hong@example.com\",\n  \"role\": \"admin\",\n  \"active\": true,\n  \"preferences\": {\n    \"theme\": \"dark\",\n    \"language\": \"ko\",\n    \"notifications\": true\n  }\n}".into()), Some(1694));
        add(
            "user:1002",
            Data::String(
                "{\n  \"id\": 1002,\n  \"name\": \"김민수\",\n  \"role\": \"user\"\n}".into(),
            ),
            Some(4332),
        );
        add(
            "user:1003",
            Data::Hash(BTreeMap::from([
                ("name".into(), "박서연".into()),
                ("role".into(), "editor".into()),
                ("email".into(), "park@example.com".into()),
            ])),
            None,
        );
        add(
            "user:roles",
            Data::Set(vec!["admin".into(), "editor".into(), "user".into()]),
            None,
        );
        add(
            "user:ranking",
            Data::ZSet(vec![
                ScoredMember {
                    member: "user:1001".into(),
                    score: "2400".into(),
                },
                ScoredMember {
                    member: "user:1002".into(),
                    score: "1850".into(),
                },
            ]),
            Some(24162),
        );
        add(
            "user:events",
            Data::List(vec![
                "signed_in".into(),
                "updated_profile".into(),
                "signed_out".into(),
            ]),
            Some(11100),
        );
        add(
            "events:audit",
            Data::Stream(vec![StreamEntry {
                id: "1734685200000-0".into(),
                fields: vec![
                    ("event".into(), "signed_in".into()),
                    ("user_id".into(), "1001".into()),
                ],
            }]),
            None,
        );
        add(
            "config:app",
            Data::String(
                "{\n  \"environment\": \"development\",\n  \"language\": \"ko\"\n}".into(),
            ),
            None,
        );
        Self::Demo(Arc::new(Mutex::new(values)))
    }

    pub fn is_connected(&self) -> bool {
        matches!(self, Self::Live { .. })
    }

    pub async fn databases(
        &self,
        current: u32,
        known_count: Option<u32>,
    ) -> Result<crate::database::DatabaseCatalog, String> {
        match self {
            Self::Live { client, .. } => crate::database::query(client, current, known_count).await,
            _ => Err("먼저 Redis 연결을 선택하세요.".into()),
        }
    }

    pub async fn connect(profile: Profile, password: String) -> Result<Self, String> {
        profile.validate()?;
        let mut redis_settings = redis::RedisConnectionInfo::default()
            .set_db(profile.db as i64)
            .set_protocol(redis::ProtocolVersion::RESP2);
        if !profile.username.is_empty() {
            redis_settings = redis_settings.set_username(&profile.username);
        }
        if !password.is_empty() {
            redis_settings = redis_settings.set_password(&password);
        }
        let info = (profile.host.as_str(), profile.port)
            .into_connection_info()
            .map_err(error)?
            .set_redis_settings(redis_settings);
        let client = redis::Client::open(info).map_err(error)?;
        let connection = open_connection(&client).await?;
        let mut ping_connection = connection.clone();
        redis::cmd("PING")
            .query_async::<String>(&mut ping_connection)
            .await
            .map_err(error)?;
        Ok(Self::Live {
            client: Box::new(client),
            connection,
        })
    }

    pub async fn scan(
        &self,
        pattern: String,
        cursor: u64,
        kind: Option<Kind>,
    ) -> Result<ScanPage, String> {
        match self {
            Self::Disconnected => Err("먼저 Redis 연결을 선택하세요.".into()),
            #[cfg(test)]
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                purge_expired(&mut values);
                let keys = values
                    .iter()
                    .filter(|(key, value)| {
                        glob_matches(&pattern, key) && kind.is_none_or(|k| k == value.data.kind())
                    })
                    .map(|(key, value)| KeySummary {
                        key: key.clone(),
                        kind: value.data.kind(),
                        ttl_ms: remaining(value.expires),
                    })
                    .collect();
                Ok(ScanPage {
                    keys,
                    ..Default::default()
                })
            }
            Self::Live { connection, .. } => {
                let mut connection = connection.clone();
                let mut next = cursor;
                let mut names = BTreeSet::new();
                let mut skipped_binary = 0;
                let started = Instant::now();
                for _ in 0..12 {
                    let mut command = redis::cmd("SCAN");
                    command
                        .arg(next)
                        .arg("MATCH")
                        .arg(&pattern)
                        .arg("COUNT")
                        .arg(200);
                    // Filter metadata client-side, keeping compatibility with Redis before SCAN TYPE.
                    let (new_cursor, keys): (u64, Vec<Vec<u8>>) =
                        command.query_async(&mut connection).await.map_err(error)?;
                    next = new_cursor;
                    for bytes in keys {
                        match String::from_utf8(bytes) {
                            Ok(key) => {
                                names.insert(key);
                            }
                            Err(_) => skipped_binary += 1,
                        }
                    }
                    if next == 0
                        || names.len() >= 200
                        || started.elapsed() > Duration::from_millis(250)
                    {
                        break;
                    }
                }
                if names.is_empty() {
                    return Ok(ScanPage {
                        cursor: next,
                        skipped_binary,
                        ..Default::default()
                    });
                }
                let names: Vec<_> = names.into_iter().collect();
                let mut pipeline = redis::pipe();
                for key in &names {
                    pipeline.cmd("TYPE").arg(key).cmd("PTTL").arg(key);
                }
                let metadata: Vec<redis::Value> =
                    pipeline.query_async(&mut connection).await.map_err(error)?;
                let mut keys = Vec::new();
                for (index, key) in names.into_iter().enumerate() {
                    let name: String =
                        redis::from_redis_value(metadata[index * 2].clone()).map_err(error)?;
                    let ttl: i64 =
                        redis::from_redis_value(metadata[index * 2 + 1].clone()).map_err(error)?;
                    let key_kind = Kind::from_redis(&name);
                    if name != "none" && kind.is_none_or(|k| k == key_kind) {
                        keys.push(KeySummary {
                            key,
                            kind: key_kind,
                            ttl_ms: ttl,
                        });
                    }
                }
                Ok(ScanPage {
                    keys,
                    cursor: next,
                    skipped_binary,
                })
            }
        }
    }

    pub async fn load(&self, key: String) -> Result<Snapshot, String> {
        match self {
            Self::Disconnected => Err("먼저 Redis 연결을 선택하세요.".into()),
            #[cfg(test)]
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                purge_expired(&mut values);
                let value = values.get(&key).ok_or("키가 없거나 만료되었습니다.")?;
                Ok(Snapshot {
                    key,
                    data: value.data.clone(),
                    ttl_ms: remaining(value.expires),
                    loaded_at: SystemTime::now(),
                    total_items: value.data.count(),
                    limited: false,
                    binary: false,
                })
            }
            Self::Live { connection, .. } => load_live(&mut connection.clone(), &key).await,
        }
    }

    // This distribution is a viewer. These entry points reject before opening a connection,
    // even if a stale UI action or an old profile requests a write.
    pub async fn save(&self, _original: Snapshot, _data: Data) -> Result<Snapshot, String> {
        Err(read_only_error())
    }

    pub async fn create(
        &self,
        _key: String,
        _data: Data,
        _ttl_seconds: Option<u64>,
    ) -> Result<Snapshot, String> {
        Err(read_only_error())
    }

    pub async fn delete(&self, _original: Snapshot) -> Result<(), String> {
        Err(read_only_error())
    }

    pub async fn set_ttl(&self, _key: String, _seconds: Option<u64>) -> Result<Snapshot, String> {
        Err(read_only_error())
    }

    pub async fn stream_add(
        &self,
        _key: String,
        _fields: BTreeMap<String, String>,
    ) -> Result<Snapshot, String> {
        Err(read_only_error())
    }

    pub async fn stream_delete(&self, _key: String, _id: String) -> Result<Snapshot, String> {
        Err(read_only_error())
    }

    pub async fn console(&self, input: String, read_only: bool) -> Result<String, String> {
        let args = console_arguments(&input, read_only)?;
        match self {
            Self::Disconnected => Err("먼저 Redis 연결을 선택하세요.".into()),
            #[cfg(test)]
            Self::Demo(_) => match args[0].as_str() {
                "PING" => Ok("PONG".into()),
                "GET" if args.len() == 2 => match self.load(args[1].clone()).await?.data {
                    Data::String(value) => Ok(value), _ => Err("WRONGTYPE: String 키를 선택하세요.".into()) },
                "TYPE" if args.len() == 2 => Ok(self.load(args[1].clone()).await?.data.kind().label().to_lowercase()),
                "TTL" if args.len() == 2 => { let ttl = self.load(args[1].clone()).await?.ttl_now(); Ok(if ttl < 0 { ttl } else { ttl / 1000 }.to_string()) }
                _ => Err("데모 콘솔은 PING, GET, TYPE, TTL을 지원합니다. 실제 서버 연결 시 다른 명령을 사용할 수 있습니다.".into()),
            },
            Self::Live { client, .. } => {
                // Dedicated connection: SELECT / transactions cannot change the workspace connection.
                let mut connection = open_connection(client).await?;
                let mut command = redis::cmd(&args[0]);
                for arg in &args[1..] { command.arg(arg); }
                let value: redis::Value = command.query_async(&mut connection).await.map_err(error)?;
                let output = render_value(&value, 0);
                Ok(if output.len() > MAX_VALUE_BYTES { format!("{}\n… 출력 크기 제한", &output[..output.floor_char_boundary(MAX_VALUE_BYTES)]) } else { output })
            }
        }
    }
}

async fn open_connection(client: &redis::Client) -> Result<MultiplexedConnection, String> {
    let config = redis::AsyncConnectionConfig::new()
        .set_connection_timeout(Some(Duration::from_secs(5)))
        .set_response_timeout(Some(Duration::from_secs(8)));
    client
        .get_multiplexed_async_connection_with_config(&config)
        .await
        .map_err(error)
}

fn read_only_error() -> String {
    "이 앱은 조회 전용입니다. 데이터와 TTL을 변경할 수 없습니다.".into()
}

#[cfg(test)]
fn remaining(expiration: Option<SystemTime>) -> i64 {
    expiration
        .map(|t| {
            t.duration_since(SystemTime::now())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        })
        .unwrap_or(-1)
}
#[cfg(test)]
fn purge_expired(values: &mut BTreeMap<String, DemoValue>) {
    values.retain(|_, value| value.expires.is_none_or(|at| at > SystemTime::now()));
}

async fn load_live(connection: &mut MultiplexedConnection, key: &str) -> Result<Snapshot, String> {
    let (kind, ttl): (String, i64) = redis::pipe()
        .cmd("TYPE")
        .arg(key)
        .cmd("PTTL")
        .arg(key)
        .query_async(connection)
        .await
        .map_err(error)?;
    if kind == "none" || ttl == -2 {
        return Err("키가 없거나 만료되었습니다.".into());
    }
    let loaded_at = SystemTime::now();
    let mut limited = false;
    let mut binary = false;
    let mut decode = |bytes: Vec<u8>| -> String {
        match String::from_utf8(bytes) {
            Ok(value) => value,
            Err(e) => {
                binary = true;
                String::from_utf8_lossy(e.as_bytes()).into_owned()
            }
        }
    };
    let (data, total_items) = match Kind::from_redis(&kind) {
        Kind::String => {
            let len: usize = redis::cmd("STRLEN")
                .arg(key)
                .query_async(connection)
                .await
                .map_err(error)?;
            limited = len > MAX_VALUE_BYTES;
            let bytes: Vec<u8> = redis::cmd("GETRANGE")
                .arg(key)
                .arg(0)
                .arg(MAX_VALUE_BYTES.saturating_sub(1))
                .query_async(connection)
                .await
                .map_err(error)?;
            (Data::String(decode(bytes)), len)
        }
        Kind::Hash => {
            let len: usize = redis::cmd("HLEN")
                .arg(key)
                .query_async(connection)
                .await
                .map_err(error)?;
            limited = len > MAX_ITEMS;
            let mut values = BTreeMap::new();
            let mut cursor = 0u64;
            loop {
                type RawHashPage = (u64, Vec<(Vec<u8>, Vec<u8>)>);
                let (next, pairs): RawHashPage = redis::cmd("HSCAN")
                    .arg(key)
                    .arg(cursor)
                    .arg("COUNT")
                    .arg(200)
                    .query_async(connection)
                    .await
                    .map_err(error)?;
                for (field, value) in pairs {
                    if values.len() < MAX_ITEMS {
                        values.insert(decode(field), decode(value));
                    } else {
                        limited = true;
                    }
                }
                cursor = next;
                if cursor == 0 || values.len() >= MAX_ITEMS {
                    break;
                }
            }
            (Data::Hash(values), len)
        }
        Kind::List => {
            let len: usize = redis::cmd("LLEN")
                .arg(key)
                .query_async(connection)
                .await
                .map_err(error)?;
            limited = len > MAX_ITEMS;
            let bytes: Vec<Vec<u8>> = redis::cmd("LRANGE")
                .arg(key)
                .arg(0)
                .arg(MAX_ITEMS - 1)
                .query_async(connection)
                .await
                .map_err(error)?;
            (
                Data::List(bytes.into_iter().map(&mut decode).collect()),
                len,
            )
        }
        Kind::Set => {
            let len: usize = redis::cmd("SCARD")
                .arg(key)
                .query_async(connection)
                .await
                .map_err(error)?;
            limited = len > MAX_ITEMS;
            let mut values = BTreeSet::new();
            let mut cursor = 0u64;
            loop {
                let (next, items): (u64, Vec<Vec<u8>>) = redis::cmd("SSCAN")
                    .arg(key)
                    .arg(cursor)
                    .arg("COUNT")
                    .arg(200)
                    .query_async(connection)
                    .await
                    .map_err(error)?;
                for item in items {
                    if values.len() < MAX_ITEMS {
                        values.insert(decode(item));
                    } else {
                        limited = true;
                    }
                }
                cursor = next;
                if cursor == 0 || values.len() >= MAX_ITEMS {
                    break;
                }
            }
            (Data::Set(values.into_iter().collect()), len)
        }
        Kind::ZSet => {
            let len: usize = redis::cmd("ZCARD")
                .arg(key)
                .query_async(connection)
                .await
                .map_err(error)?;
            limited = len > MAX_ITEMS;
            let bytes: Vec<(Vec<u8>, String)> = redis::cmd("ZRANGE")
                .arg(key)
                .arg(0)
                .arg(MAX_ITEMS - 1)
                .arg("WITHSCORES")
                .query_async(connection)
                .await
                .map_err(error)?;
            (
                Data::ZSet(
                    bytes
                        .into_iter()
                        .map(|(member, score)| ScoredMember {
                            member: decode(member),
                            score,
                        })
                        .collect(),
                ),
                len,
            )
        }
        Kind::Stream => {
            let len: usize = redis::cmd("XLEN")
                .arg(key)
                .query_async(connection)
                .await
                .map_err(error)?;
            limited = len > MAX_ITEMS;
            let entries: Vec<(String, Vec<Vec<u8>>)> = redis::cmd("XRANGE")
                .arg(key)
                .arg("-")
                .arg("+")
                .arg("COUNT")
                .arg(MAX_ITEMS)
                .query_async(connection)
                .await
                .map_err(error)?;
            let entries = entries
                .into_iter()
                .map(|(id, fields)| StreamEntry {
                    id,
                    fields: fields
                        .chunks(2)
                        .filter(|p| p.len() == 2)
                        .map(|pair| (decode(pair[0].clone()), decode(pair[1].clone())))
                        .collect(),
                })
                .collect();
            (Data::Stream(entries), len)
        }
        Kind::Other => (
            Data::Unsupported(format!("{kind} 자료형은 현재 읽기 전용입니다.")),
            0,
        ),
    };
    limited |= data.editor_text().len() > MAX_VALUE_BYTES;
    Ok(Snapshot {
        key: key.to_owned(),
        data,
        ttl_ms: ttl,
        loaded_at,
        total_items,
        limited,
        binary,
    })
}

pub fn console_arguments(input: &str, _read_only: bool) -> Result<Vec<String>, String> {
    let mut args =
        shell_words::split(input).map_err(|e| format!("명령어의 따옴표를 확인하세요: {e}"))?;
    if args.is_empty() {
        return Err("명령어를 입력하세요.".into());
    }
    args[0] = args[0].to_ascii_uppercase();
    const READ: &[&str] = &[
        "PING",
        "ECHO",
        "GET",
        "MGET",
        "TYPE",
        "TTL",
        "PTTL",
        "EXISTS",
        "STRLEN",
        "GETRANGE",
        "HGET",
        "HMGET",
        "HGETALL",
        "HLEN",
        "HSCAN",
        "HKEYS",
        "HVALS",
        "LRANGE",
        "LLEN",
        "LINDEX",
        "SCARD",
        "SISMEMBER",
        "SSCAN",
        "ZRANGE",
        "ZREVRANGE",
        "ZCARD",
        "ZSCORE",
        "XRANGE",
        "XREVRANGE",
        "XLEN",
        "SCAN",
        "DBSIZE",
        "INFO",
        "TIME",
    ];
    if READ.contains(&args[0].as_str()) {
        return Ok(args);
    }
    Err(read_only_error())
}

fn render_value(value: &redis::Value, depth: usize) -> String {
    if depth > 12 {
        return "…".into();
    }
    match value {
        redis::Value::Nil => "(nil)".into(),
        redis::Value::Okay => "OK".into(),
        redis::Value::Int(v) => v.to_string(),
        redis::Value::Double(v) => v.to_string(),
        redis::Value::SimpleString(v) => v.clone(),
        redis::Value::BulkString(v) => String::from_utf8_lossy(v).into_owned(),
        redis::Value::Array(values) | redis::Value::Set(values) => values
            .iter()
            .enumerate()
            .map(|(i, value)| format!("{}) {}", i + 1, render_value(value, depth + 1)))
            .collect::<Vec<_>>()
            .join("\n"),
        other => format!("{other:?}"),
    }
}

// Redis-style glob matching for the local demo (including *, ?, [] and escaping).
#[cfg(test)]
fn glob_matches(pattern: &str, value: &str) -> bool {
    fn matches(
        pattern: &[char],
        value: &[char],
        memo: &mut BTreeMap<(usize, usize), bool>,
        p: usize,
        v: usize,
    ) -> bool {
        if let Some(result) = memo.get(&(p, v)) {
            return *result;
        }
        let result = if p == pattern.len() {
            v == value.len()
        } else if pattern[p] == '*' {
            matches(pattern, value, memo, p + 1, v)
                || (v < value.len() && matches(pattern, value, memo, p, v + 1))
        } else if v == value.len() {
            false
        } else {
            match pattern[p] {
                '?' => matches(pattern, value, memo, p + 1, v + 1),
                '\\' if p + 1 < pattern.len() => {
                    pattern[p + 1] == value[v] && matches(pattern, value, memo, p + 2, v + 1)
                }
                '[' => {
                    let mut end = p + 1;
                    while end < pattern.len() && pattern[end] != ']' {
                        end += 1;
                    }
                    if end == pattern.len() {
                        value[v] == '[' && matches(pattern, value, memo, p + 1, v + 1)
                    } else {
                        let negate = pattern.get(p + 1) == Some(&'^');
                        let mut i = p + 1 + usize::from(negate);
                        let mut found = false;
                        while i < end {
                            if i + 2 < end && pattern[i + 1] == '-' {
                                found |= pattern[i] <= value[v] && value[v] <= pattern[i + 2];
                                i += 3;
                            } else {
                                found |= pattern[i] == value[v];
                                i += 1;
                            }
                        }
                        (found != negate) && matches(pattern, value, memo, end + 1, v + 1)
                    }
                }
                c => c == value[v] && matches(pattern, value, memo, p + 1, v + 1),
            }
        };
        memo.insert((p, v), result);
        result
    }
    matches(
        &pattern.chars().collect::<Vec<_>>(),
        &value.chars().collect::<Vec<_>>(),
        &mut BTreeMap::new(),
        0,
        0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn disconnected_backend_cannot_read_or_execute_console_commands() {
        let backend = Backend::Disconnected;
        assert!(backend.scan("*".into(), 0, None).await.is_err());
        assert!(backend.load("key".into()).await.is_err());
        assert!(backend.console("PING".into(), true).await.is_err());
    }
    #[test]
    fn demo_search_uses_patterns_not_substring_matching() {
        assert!(glob_matches("user:*", "user:1001"));
        assert!(!glob_matches("user:*", "config:user:1"));
        assert!(glob_matches("user:100[1-3]", "user:1002"));
        assert!(glob_matches("한?*", "한글키"));
        assert!(glob_matches(r"literal\*", "literal*"));
    }
    #[test]
    fn console_read_only_is_enforced_before_any_request() {
        assert!(console_arguments("SET k v", true).is_err());
        assert!(console_arguments("FLUSHALL", false).is_err());
        assert!(console_arguments("EVAL 'return 1' 0", false).is_err());
        assert!(console_arguments("GET 'a b'", true).is_ok());
    }
    async fn assert_writes_blocked(
        backend: &Backend,
        snapshot: Snapshot,
        new_key: &str,
        stream_key: &str,
    ) {
        assert!(
            backend
                .save(snapshot.clone(), Data::String("changed".into()))
                .await
                .is_err()
        );
        assert!(backend.delete(snapshot).await.is_err());
        assert!(
            backend
                .create(new_key.into(), Data::String("new".into()), None)
                .await
                .is_err()
        );
        assert!(backend.set_ttl(new_key.into(), Some(1)).await.is_err());
        assert!(backend.set_ttl(new_key.into(), None).await.is_err());
        assert!(
            backend
                .stream_add(
                    stream_key.into(),
                    BTreeMap::from([("event".into(), "changed".into())])
                )
                .await
                .is_err()
        );
        assert!(
            backend
                .stream_delete(stream_key.into(), "1-0".into())
                .await
                .is_err()
        );
        for command in [
            "SET key value",
            "GETDEL key",
            "GETEX key EX 1",
            "DEL key",
            "EXPIRE key 1",
            "PERSIST key",
            "HSET key f v",
            "XADD key * f v",
            "EVAL 'return 1' 0",
            "MIGRATE host 6379 key 0 100",
            "CONFIG GET *",
            "CLIENT LIST",
            "SORT key STORE dest",
            "FLUSHDB",
        ] {
            assert!(
                backend.console(command.into(), false).await.is_err(),
                "accepted {command}"
            );
        }
    }

    #[tokio::test]
    async fn viewer_rejects_all_mutations_even_with_an_old_writable_flag() {
        let backend = Backend::demo();
        let original = backend.load("user:1001".into()).await.unwrap();
        assert_writes_blocked(&backend, original.clone(), "blocked:new", "events:audit").await;
        assert_eq!(
            backend.load("user:1001".into()).await.unwrap().data,
            original.data
        );
        assert!(backend.load("blocked:new".into()).await.is_err());
        assert_eq!(
            backend
                .load("events:audit".into())
                .await
                .unwrap()
                .total_items,
            1
        );
    }

    #[tokio::test]
    async fn demo_filters_and_loads_without_changing_values() {
        let backend = Backend::demo();
        let page = backend
            .scan("user:*".into(), 0, Some(Kind::Hash))
            .await
            .unwrap();
        assert_eq!(page.keys.len(), 1);
        assert_eq!(page.keys[0].key, "user:1003");
        assert_eq!(backend.console("PING".into(), false).await.unwrap(), "PONG");
        assert!(
            backend
                .console("GET user:1001".into(), false)
                .await
                .unwrap()
                .contains("홍길동")
        );
    }

    #[tokio::test]
    #[ignore = "requires a dedicated local Redis; set REDIS_MANAGER_TEST_PORT"]
    async fn live_redis_read_only_viewer_database_catalog() {
        let port: u16 = std::env::var("REDIS_MANAGER_TEST_PORT")
            .unwrap()
            .parse()
            .unwrap();
        let client = redis::Client::open(("127.0.0.1", port)).unwrap();
        let mut fixture = client.get_multiplexed_async_connection().await.unwrap();
        let prefix = format!("redis-manager:catalog:{}", unix_millis(SystemTime::now()));
        let shared = format!("{prefix}:key:1");
        let second = format!("{prefix}:key:2");
        let third = format!("{prefix}:key:10");
        redis::cmd("SELECT")
            .arg(20)
            .query_async::<()>(&mut fixture)
            .await
            .expect("catalog test requires a dedicated Redis with databases 32");
        redis::cmd("MSET")
            .arg(&shared)
            .arg("DB20")
            .arg(&second)
            .arg("two")
            .arg(&third)
            .arg("ten")
            .query_async::<()>(&mut fixture)
            .await
            .unwrap();
        redis::cmd("SELECT")
            .arg(31)
            .query_async::<()>(&mut fixture)
            .await
            .unwrap();
        redis::cmd("SET")
            .arg(&shared)
            .arg("DB31")
            .query_async::<()>(&mut fixture)
            .await
            .unwrap();
        let profile = Profile {
            id: "catalog".into(),
            name: "Catalog".into(),
            host: "127.0.0.1".into(),
            port,
            username: String::new(),
            db: 20,
            remember_password: false,
            read_only: true,
        };
        let backend = Backend::connect(profile.clone(), String::new())
            .await
            .unwrap();
        let catalog = backend.databases(20, None).await.unwrap();
        assert_eq!(catalog.total_databases, Some(32));
        assert_eq!(catalog.choices(20).len(), 32);
        assert_eq!(catalog.choice(20).keys, Some(3));
        assert_eq!(catalog.choice(31).keys, Some(1));
        assert_eq!(catalog.choice(19).keys, Some(0));
        // Probing SELECT must never move the workspace to the final probed DB.
        assert_eq!(
            backend.load(shared.clone()).await.unwrap().data,
            Data::String("DB20".into())
        );
        let invalid = Profile {
            db: 32,
            ..profile.clone()
        };
        assert!(Backend::connect(invalid, String::new()).await.is_err());
        let cached = backend
            .databases(20, catalog.total_databases)
            .await
            .unwrap();
        assert_eq!(cached.choice(31).keys, Some(1));

        let username = format!("rm-catalog-{}", unix_millis(SystemTime::now()));
        let password = format!("temporary-{username}");
        redis::cmd("ACL")
            .arg("SETUSER")
            .arg(&username)
            .arg("reset")
            .arg("on")
            .arg(format!(">{password}"))
            .arg("~*")
            .arg("+ping")
            .arg("+select")
            .arg("+dbsize")
            .query_async::<()>(&mut fixture)
            .await
            .unwrap();
        let limited = Backend::connect(
            Profile {
                username: username.clone(),
                ..profile
            },
            password,
        )
        .await
        .unwrap();
        let partial = limited.databases(20, None).await.unwrap();
        assert_eq!(partial.total_databases, Some(32));
        assert_eq!(partial.choice(20).keys, Some(3));
        assert_eq!(partial.choice(31).keys, None);
        assert!(!partial.counts_complete && partial.notice.is_some());
        redis::cmd("ACL")
            .arg("SETUSER")
            .arg(&username)
            .arg("-select")
            .query_async::<()>(&mut fixture)
            .await
            .unwrap();
        let current_only = limited.databases(20, None).await;
        assert!(current_only.is_err()); // Fresh connection cannot select DB20 after SELECT is denied.
        redis::cmd("ACL")
            .arg("DELUSER")
            .arg(&username)
            .query_async::<u64>(&mut fixture)
            .await
            .unwrap();

        redis::cmd("DEL")
            .arg(&shared)
            .query_async::<u64>(&mut fixture)
            .await
            .unwrap();
        redis::cmd("SELECT")
            .arg(20)
            .query_async::<()>(&mut fixture)
            .await
            .unwrap();
        redis::cmd("DEL")
            .arg(&[shared, second, third])
            .query_async::<u64>(&mut fixture)
            .await
            .unwrap();
    }

    #[tokio::test]
    #[ignore = "requires a dedicated local Redis; set REDIS_MANAGER_TEST_PORT"]
    async fn live_redis_read_only_viewer() {
        // Fixture setup/cleanup uses a separate raw test client, never the viewer API.
        let port: u16 = std::env::var("REDIS_MANAGER_TEST_PORT")
            .expect("set REDIS_MANAGER_TEST_PORT")
            .parse()
            .unwrap();
        let profile = Profile {
            id: "integration".into(),
            name: "Integration".into(),
            host: "127.0.0.1".into(),
            port,
            username: String::new(),
            db: 0,
            remember_password: false,
            read_only: false,
        };
        let client = redis::Client::open(("127.0.0.1", port)).unwrap();
        let mut fixture = client.get_multiplexed_async_connection().await.unwrap();
        let prefix = format!("redis-manager:test:{}", unix_millis(SystemTime::now()));
        let key = |suffix: &str| format!("{prefix}:{suffix}");
        let kinds = [
            Kind::String,
            Kind::Hash,
            Kind::List,
            Kind::Set,
            Kind::ZSet,
            Kind::Stream,
        ];
        let mut setup = redis::pipe();
        setup
            .cmd("SET")
            .arg(key("STRING"))
            .arg("한글 조회 값")
            .arg("EX")
            .arg(60)
            .ignore()
            .cmd("HSET")
            .arg(key("HASH"))
            .arg("name")
            .arg("hong")
            .ignore()
            .cmd("RPUSH")
            .arg(key("LIST"))
            .arg("first")
            .arg("second")
            .ignore()
            .cmd("SADD")
            .arg(key("SET"))
            .arg("admin")
            .arg("user")
            .ignore()
            .cmd("ZADD")
            .arg(key("ZSET"))
            .arg(100)
            .arg("alice")
            .ignore()
            .cmd("XADD")
            .arg(key("STREAM"))
            .arg("1-0")
            .arg("event")
            .arg("created")
            .ignore()
            .cmd("SET")
            .arg(key("binary"))
            .arg(&[0xffu8, 0x00, 0xfe][..])
            .ignore()
            .cmd("SET")
            .arg(key("big"))
            .arg(vec![b'x'; MAX_VALUE_BYTES + 256])
            .ignore();
        setup.query_async::<()>(&mut fixture).await.unwrap();
        let backend = Backend::connect(profile, String::new()).await.unwrap();
        for kind in kinds {
            let snapshot = backend.load(key(kind.label())).await.unwrap();
            assert_eq!(snapshot.data.kind(), kind);
            let mut cursor = 0;
            let mut found = false;
            loop {
                let page = backend
                    .scan(format!("{prefix}:*"), cursor, Some(kind))
                    .await
                    .unwrap();
                found |= page.keys.iter().any(|entry| entry.key == key(kind.label()));
                cursor = page.cursor;
                if cursor == 0 {
                    break;
                }
            }
            assert!(found, "missing {kind}");
        }
        let original = backend.load(key("STRING")).await.unwrap();
        assert_writes_blocked(&backend, original.clone(), &key("new"), &key("STREAM")).await;
        assert!(backend.set_ttl(key("STRING"), None).await.is_err());
        assert_eq!(
            backend.load(key("STRING")).await.unwrap().data,
            original.data
        );
        let ttl: i64 = redis::cmd("PTTL")
            .arg(key("STRING"))
            .query_async(&mut fixture)
            .await
            .unwrap();
        assert!(ttl > 0 && ttl <= 60_000);
        let exists: bool = redis::cmd("EXISTS")
            .arg(key("new"))
            .query_async(&mut fixture)
            .await
            .unwrap();
        assert!(!exists);
        assert_eq!(backend.load(key("STREAM")).await.unwrap().total_items, 1);
        let binary = backend.load(key("binary")).await.unwrap();
        assert!(binary.binary && !binary.editable());
        let big = backend.load(key("big")).await.unwrap();
        assert!(big.limited && !big.editable());
        assert_eq!(backend.console("PING".into(), false).await.unwrap(), "PONG");
        assert!(
            backend
                .console(format!("GET {}", key("STRING")), false)
                .await
                .unwrap()
                .contains("한글 조회 값")
        );
        let cleanup: Vec<_> = kinds
            .iter()
            .map(|kind| key(kind.label()))
            .chain([key("binary"), key("big")])
            .collect();
        redis::cmd("DEL")
            .arg(cleanup)
            .query_async::<i64>(&mut fixture)
            .await
            .unwrap();
    }
}
