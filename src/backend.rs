use crate::model::*;
use redis::{IntoConnectionInfo, aio::MultiplexedConnection};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime},
};

#[derive(Clone)]
pub enum Backend {
    Demo(Arc<Mutex<BTreeMap<String, DemoValue>>>),
    Live {
        client: Box<redis::Client>,
        connection: MultiplexedConnection,
    },
}

impl std::fmt::Debug for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.is_demo() {
            "Backend::Demo"
        } else {
            "Backend::Live"
        })
    }
}

#[derive(Debug, Clone)]
pub struct DemoValue {
    data: Data,
    expires: Option<SystemTime>,
}

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

impl Backend {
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

    pub fn is_demo(&self) -> bool {
        matches!(self, Self::Demo(_))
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

    pub async fn save(&self, original: Snapshot, data: Data) -> Result<Snapshot, String> {
        if !original.editable() {
            return Err("일부만 읽은 데이터 또는 바이너리 데이터는 덮어쓸 수 없습니다.".into());
        }
        if original.data.kind() != data.kind() {
            return Err("기존 키와 자료형이 다릅니다.".into());
        }
        match self {
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                purge_expired(&mut values);
                let current = values
                    .get_mut(&original.key)
                    .ok_or("키가 만료되었습니다. 다시 조회하세요.")?;
                if !current.data.equivalent(&original.data) {
                    return Err(conflict());
                }
                current.data = data;
            }
            Self::Live { client, .. } => {
                let mut connection = open_connection(client).await?;
                redis::cmd("WATCH")
                    .arg(&original.key)
                    .query_async::<()>(&mut connection)
                    .await
                    .map_err(error)?;
                let current = load_live(&mut connection, &original.key).await?;
                if current.limited || current.binary || !current.data.equivalent(&original.data) {
                    return Err(conflict());
                }
                let expiration = current.expiration();
                let mut pipeline = redis::pipe();
                pipeline.atomic().cmd("DEL").arg(&original.key).ignore();
                append_write(&mut pipeline, &original.key, &data)?;
                if let Some(expires) = expiration {
                    pipeline
                        .cmd("PEXPIREAT")
                        .arg(&original.key)
                        .arg(unix_millis(expires))
                        .ignore();
                }
                let committed: Option<()> = pipeline
                    .query_async(&mut connection)
                    .await
                    .map_err(write_error)?;
                if committed.is_none() {
                    return Err(conflict());
                }
            }
        }
        self.load(original.key).await
    }

    pub async fn create(
        &self,
        key: String,
        data: Data,
        ttl_seconds: Option<u64>,
    ) -> Result<Snapshot, String> {
        if key.is_empty() {
            return Err("키 이름을 입력하세요.".into());
        }
        match self {
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                purge_expired(&mut values);
                if values.contains_key(&key) {
                    return Err("같은 이름의 키가 이미 있습니다.".into());
                }
                values.insert(
                    key.clone(),
                    DemoValue {
                        data,
                        expires: ttl_seconds.map(|s| SystemTime::now() + Duration::from_secs(s)),
                    },
                );
            }
            Self::Live { client, .. } => {
                let mut connection = open_connection(client).await?;
                redis::cmd("WATCH")
                    .arg(&key)
                    .query_async::<()>(&mut connection)
                    .await
                    .map_err(error)?;
                let exists: bool = redis::cmd("EXISTS")
                    .arg(&key)
                    .query_async(&mut connection)
                    .await
                    .map_err(error)?;
                if exists {
                    return Err("같은 이름의 키가 이미 있습니다.".into());
                }
                let mut pipeline = redis::pipe();
                pipeline.atomic();
                append_write(&mut pipeline, &key, &data)?;
                if let Some(seconds) = ttl_seconds {
                    pipeline.cmd("EXPIRE").arg(&key).arg(seconds).ignore();
                }
                let committed: Option<()> = pipeline
                    .query_async(&mut connection)
                    .await
                    .map_err(write_error)?;
                if committed.is_none() {
                    return Err(conflict());
                }
            }
        }
        self.load(key).await
    }

    pub async fn delete(&self, original: Snapshot) -> Result<(), String> {
        match self {
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                purge_expired(&mut values);
                if let Some(current) = values.get(&original.key)
                    && !current.data.equivalent(&original.data)
                {
                    return Err(conflict());
                }
                values.remove(&original.key);
                Ok(())
            }
            Self::Live { client, .. } => {
                // Refuse to delete a key which changed after it was opened.
                if original.limited || original.binary {
                    return Err("일부만 조회된 키는 이 버전에서 삭제할 수 없습니다.".into());
                }
                let mut connection = open_connection(client).await?;
                redis::cmd("WATCH")
                    .arg(&original.key)
                    .query_async::<()>(&mut connection)
                    .await
                    .map_err(error)?;
                let current = load_live(&mut connection, &original.key).await?;
                if !current.data.equivalent(&original.data) {
                    return Err(conflict());
                }
                let committed: Option<(i64,)> = redis::pipe()
                    .atomic()
                    .cmd("DEL")
                    .arg(&original.key)
                    .query_async(&mut connection)
                    .await
                    .map_err(write_error)?;
                if committed.is_none() {
                    Err(conflict())
                } else {
                    Ok(())
                }
            }
        }
    }

    pub async fn set_ttl(&self, key: String, seconds: Option<u64>) -> Result<Snapshot, String> {
        match self {
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                purge_expired(&mut values);
                let value = values.get_mut(&key).ok_or("키가 없거나 만료되었습니다.")?;
                value.expires = seconds.map(|s| SystemTime::now() + Duration::from_secs(s));
            }
            Self::Live { connection, .. } => {
                let mut connection = connection.clone();
                let mut command = redis::cmd(if seconds.is_some() {
                    "EXPIRE"
                } else {
                    "PERSIST"
                });
                command.arg(&key);
                if let Some(seconds) = seconds {
                    command.arg(seconds);
                }
                command
                    .query_async::<i64>(&mut connection)
                    .await
                    .map_err(write_error)?;
            }
        }
        self.load(key).await
    }

    pub async fn stream_add(
        &self,
        key: String,
        fields: BTreeMap<String, String>,
    ) -> Result<Snapshot, String> {
        if fields.is_empty() {
            return Err("한 개 이상의 필드를 입력하세요.".into());
        }
        match self {
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                let value = values.get_mut(&key).ok_or("키가 없습니다.")?;
                let Data::Stream(entries) = &mut value.data else {
                    return Err("Stream 자료형이 아닙니다.".into());
                };
                entries.push(StreamEntry {
                    id: format!("{}-0", unix_millis(SystemTime::now())),
                    fields: fields.into_iter().collect(),
                });
            }
            Self::Live { connection, .. } => {
                let mut connection = connection.clone();
                let mut command = redis::cmd("XADD");
                command.arg(&key).arg("NOMKSTREAM").arg("*");
                for (field, value) in fields {
                    command.arg(field).arg(value);
                }
                let id: Option<String> = command
                    .query_async(&mut connection)
                    .await
                    .map_err(write_error)?;
                if id.is_none() {
                    return Err("Stream이 삭제되었습니다. 다시 조회하세요.".into());
                }
            }
        }
        self.load(key).await
    }

    pub async fn stream_delete(&self, key: String, id: String) -> Result<Snapshot, String> {
        match self {
            Self::Demo(values) => {
                let mut values = values.lock().map_err(error)?;
                let value = values.get_mut(&key).ok_or("키가 없습니다.")?;
                let Data::Stream(entries) = &mut value.data else {
                    return Err("Stream 자료형이 아닙니다.".into());
                };
                entries.retain(|entry| entry.id != id);
            }
            Self::Live { connection, .. } => {
                redis::cmd("XDEL")
                    .arg(&key)
                    .arg(id)
                    .query_async::<i64>(&mut connection.clone())
                    .await
                    .map_err(write_error)?;
            }
        }
        self.load(key).await
    }

    pub async fn console(&self, input: String, read_only: bool) -> Result<String, String> {
        let args = console_arguments(&input, read_only)?;
        match self {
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
                let value: redis::Value = command.query_async(&mut connection).await.map_err(write_error)?;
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

fn conflict() -> String {
    "서버 값이 조회 이후 변경되었습니다. 새로고침한 뒤 다시 편집하세요.".into()
}
fn write_error(e: redis::RedisError) -> String {
    if e.is_io_error() || e.is_timeout() {
        "연결이 끊겨 작업 결과를 확인하지 못했습니다. 다시 실행하기 전에 서버 값을 새로고침하세요."
            .into()
    } else {
        e.to_string()
    }
}

fn remaining(expiration: Option<SystemTime>) -> i64 {
    expiration
        .map(|t| {
            t.duration_since(SystemTime::now())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0)
        })
        .unwrap_or(-1)
}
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

fn append_write(pipeline: &mut redis::Pipeline, key: &str, data: &Data) -> Result<(), String> {
    match data {
        Data::String(value) => {
            pipeline.cmd("SET").arg(key).arg(value).ignore();
        }
        Data::Hash(values) => {
            if values.is_empty() {
                return Err("빈 Hash는 저장할 수 없습니다.".into());
            }
            pipeline.cmd("HSET").arg(key);
            for (field, value) in values {
                pipeline.arg(field).arg(value);
            }
            pipeline.ignore();
        }
        Data::List(values) | Data::Set(values) => {
            if values.is_empty() {
                return Err("빈 컬렉션은 저장할 수 없습니다.".into());
            }
            pipeline
                .cmd(if matches!(data, Data::List(_)) {
                    "RPUSH"
                } else {
                    "SADD"
                })
                .arg(key)
                .arg(values)
                .ignore();
        }
        Data::ZSet(values) => {
            if values.is_empty() {
                return Err("빈 Sorted Set은 저장할 수 없습니다.".into());
            }
            pipeline.cmd("ZADD").arg(key);
            for value in values {
                pipeline.arg(&value.score).arg(&value.member);
            }
            pipeline.ignore();
        }
        Data::Stream(entries) => {
            for entry in entries {
                pipeline.cmd("XADD").arg(key).arg(&entry.id);
                for (field, value) in &entry.fields {
                    pipeline.arg(field).arg(value);
                }
                pipeline.ignore();
            }
        }
        Data::Unsupported(_) => return Err("지원하지 않는 자료형입니다.".into()),
    }
    Ok(())
}

pub fn console_arguments(input: &str, read_only: bool) -> Result<Vec<String>, String> {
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
    const WRITE: &[&str] = &[
        "SET",
        "MSET",
        "DEL",
        "UNLINK",
        "EXPIRE",
        "PEXPIRE",
        "EXPIREAT",
        "PEXPIREAT",
        "PERSIST",
        "INCR",
        "INCRBY",
        "DECR",
        "DECRBY",
        "HSET",
        "HDEL",
        "LPUSH",
        "RPUSH",
        "LSET",
        "LPOP",
        "RPOP",
        "LREM",
        "LTRIM",
        "SADD",
        "SREM",
        "ZADD",
        "ZREM",
        "ZINCRBY",
        "XADD",
        "XDEL",
    ];
    if READ.contains(&args[0].as_str()) {
        return Ok(args);
    }
    if WRITE.contains(&args[0].as_str()) {
        if read_only {
            return Err("읽기 전용 연결에서는 쓰기 명령을 실행할 수 없습니다.".into());
        }
        return Ok(args);
    }
    Err("이 콘솔에서는 일반 조회·편집 명령만 지원합니다. 서버 관리·전체 삭제·구독·차단 명령은 지원하지 않습니다.".into())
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
    #[tokio::test]
    async fn editing_detects_concurrent_changes_and_preserves_expiration() {
        let backend = Backend::demo();
        let original = backend.load("user:1001".into()).await.unwrap();
        let expiration = original.expiration().unwrap();
        let saved = backend
            .save(original.clone(), Data::String("edited".into()))
            .await
            .unwrap();
        assert!(
            saved
                .expiration()
                .unwrap()
                .duration_since(expiration)
                .unwrap_or_default()
                < Duration::from_millis(5)
        );
        assert!(
            backend
                .save(original, Data::String("stale overwrite".into()))
                .await
                .is_err()
        );
        assert_eq!(
            backend.load("user:1001".into()).await.unwrap().data,
            Data::String("edited".into())
        );
    }
    #[tokio::test]
    async fn expired_keys_and_existing_keys_cannot_be_overwritten_by_create() {
        let backend = Backend::demo();
        assert!(
            backend
                .create("user:1001".into(), Data::String("x".into()), None)
                .await
                .is_err()
        );
        backend
            .create("test:expires".into(), Data::String("x".into()), Some(0))
            .await
            .unwrap_err();
        assert!(backend.load("test:expires".into()).await.is_err());
    }

    #[tokio::test]
    #[ignore = "requires a dedicated local Redis; set REDIS_MANAGER_TEST_PORT"]
    async fn live_redis_round_trip_and_conflict_protection() {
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
        let backend = Backend::connect(profile, String::new()).await.unwrap();
        let prefix = format!("redis-manager:test:{}", unix_millis(SystemTime::now()));
        let mut cleanup = Vec::new();
        for kind in [Kind::String, Kind::Hash, Kind::List, Kind::Set, Kind::ZSet] {
            let key = format!("{prefix}:{}", kind.label());
            cleanup.push(key.clone());
            let data = Data::parse(kind, kind.template()).unwrap();
            let original = backend
                .create(key.clone(), data.clone(), Some(60))
                .await
                .unwrap();
            assert!(original.data.equivalent(&data), "round trip for {kind}");
            assert!(
                backend
                    .create(key.clone(), data.clone(), None)
                    .await
                    .is_err()
            );
            tokio::time::sleep(Duration::from_millis(60)).await;
            let saved = backend.save(original.clone(), data).await.unwrap();
            assert!(saved.ttl_now() > 0 && saved.ttl_now() < original.ttl_ms);
            let diff = unix_millis(saved.expiration().unwrap())
                - unix_millis(original.expiration().unwrap());
            assert!(diff.abs() < 100, "expiration drift {diff} ms for {kind}");
            let scan = backend
                .scan(format!("{prefix}:*"), 0, Some(kind))
                .await
                .unwrap();
            assert!(scan.keys.iter().any(|entry| entry.key == key));
        }
        let key = format!("{prefix}:STRING");
        let original = backend.load(key.clone()).await.unwrap();
        let Backend::Live { connection, .. } = &backend else {
            unreachable!()
        };
        let mut direct = connection.clone();
        redis::cmd("SET")
            .arg(&key)
            .arg("external change")
            .arg("KEEPTTL")
            .query_async::<()>(&mut direct)
            .await
            .unwrap();
        assert!(
            backend
                .save(original.clone(), Data::String("stale overwrite".into()))
                .await
                .is_err()
        );
        assert!(backend.delete(original).await.is_err());
        assert_eq!(
            backend.load(key).await.unwrap().data,
            Data::String("external change".into())
        );

        let stream_key = format!("{prefix}:STREAM");
        cleanup.push(stream_key.clone());
        let stream = backend
            .create(
                stream_key.clone(),
                Data::Stream(vec![StreamEntry {
                    id: "*".into(),
                    fields: vec![("event".into(), "created".into())],
                }]),
                None,
            )
            .await
            .unwrap();
        assert_eq!(stream.total_items, 1);
        let stream = backend
            .stream_add(
                stream_key.clone(),
                BTreeMap::from([("event".into(), "updated".into())]),
            )
            .await
            .unwrap();
        assert_eq!(stream.total_items, 2);
        let Data::Stream(entries) = stream.data else {
            panic!("stream expected")
        };
        let stream = backend
            .stream_delete(stream_key, entries[0].id.clone())
            .await
            .unwrap();
        assert_eq!(stream.total_items, 1);

        let binary_key = format!("{prefix}:binary");
        cleanup.push(binary_key.clone());
        redis::cmd("SET")
            .arg(&binary_key)
            .arg(&[0xffu8, 0x00, 0xfe][..])
            .query_async::<()>(&mut direct)
            .await
            .unwrap();
        let binary = backend.load(binary_key).await.unwrap();
        assert!(binary.binary);
        assert!(!binary.editable());
        let big_key = format!("{prefix}:big");
        cleanup.push(big_key.clone());
        redis::cmd("SET")
            .arg(&big_key)
            .arg(vec![b'x'; MAX_VALUE_BYTES + 256])
            .query_async::<()>(&mut direct)
            .await
            .unwrap();
        let big = backend.load(big_key).await.unwrap();
        assert!(big.limited);
        assert!(!big.editable());
        assert!(
            backend
                .console("SET forbidden value".into(), true)
                .await
                .is_err()
        );
        assert_eq!(backend.console("PING".into(), true).await.unwrap(), "PONG");
        for key in cleanup {
            redis::cmd("DEL")
                .arg(key)
                .query_async::<i64>(&mut direct)
                .await
                .unwrap();
        }
    }
}
