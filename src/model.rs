use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
#[cfg(test)]
use std::time::Duration;
use std::time::SystemTime;

pub const MAX_ITEMS: usize = 500;
pub const MAX_VALUE_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_KEYS: usize = 5_000;
pub const PAGE_SIZE: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub db: u32,
    pub remember_password: bool,
    pub read_only: bool,
}

impl Profile {
    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("연결 이름을 입력하세요.".into());
        }
        if self.host.trim().is_empty() || self.host.contains(['/', '\\', '@']) {
            return Err("호스트에는 IP 또는 서버 이름을 입력하세요.".into());
        }
        if self.port == 0 {
            return Err("포트는 1~65535 사이여야 합니다.".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    String,
    Hash,
    List,
    Set,
    ZSet,
    Stream,
    Other,
}

impl Kind {
    pub const CREATABLE: [Self; 6] = [
        Self::String,
        Self::Hash,
        Self::List,
        Self::Set,
        Self::ZSet,
        Self::Stream,
    ];
    pub fn from_redis(value: &str) -> Self {
        match value {
            "string" => Self::String,
            "hash" => Self::Hash,
            "list" => Self::List,
            "set" => Self::Set,
            "zset" => Self::ZSet,
            "stream" => Self::Stream,
            _ => Self::Other,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::String => "STRING",
            Self::Hash => "HASH",
            Self::List => "LIST",
            Self::Set => "SET",
            Self::ZSet => "ZSET",
            Self::Stream => "STREAM",
            Self::Other => "OTHER",
        }
    }
    pub fn template(self) -> &'static str {
        match self {
            Self::String => "{\n  \"name\": \"새 데이터\"\n}",
            Self::Hash => "{\n  \"name\": \"홍길동\",\n  \"role\": \"user\"\n}",
            Self::List | Self::Set => "[\n  \"first\",\n  \"second\"\n]",
            Self::ZSet => "[\n  { \"member\": \"user:1001\", \"score\": \"100\" }\n]",
            Self::Stream => "{\n  \"event\": \"created\",\n  \"user_id\": \"1001\"\n}",
            Self::Other => "",
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone)]
pub struct KeySummary {
    pub key: String,
    pub kind: Kind,
    pub ttl_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredMember {
    pub member: String,
    pub score: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamEntry {
    pub id: String,
    pub fields: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    String(String),
    Hash(BTreeMap<String, String>),
    List(Vec<String>),
    Set(Vec<String>),
    ZSet(Vec<ScoredMember>),
    Stream(Vec<StreamEntry>),
    Unsupported(String),
}

impl Data {
    pub fn kind(&self) -> Kind {
        match self {
            Self::String(_) => Kind::String,
            Self::Hash(_) => Kind::Hash,
            Self::List(_) => Kind::List,
            Self::Set(_) => Kind::Set,
            Self::ZSet(_) => Kind::ZSet,
            Self::Stream(_) => Kind::Stream,
            Self::Unsupported(_) => Kind::Other,
        }
    }
    pub fn editor_text(&self) -> String {
        match self {
            Self::String(v) | Self::Unsupported(v) => v.clone(),
            Self::Hash(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
            Self::List(v) | Self::Set(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
            Self::ZSet(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
            Self::Stream(v) => serde_json::to_string_pretty(v).unwrap_or_default(),
        }
    }
    pub fn count(&self) -> usize {
        match self {
            Self::String(v) | Self::Unsupported(v) => v.len(),
            Self::Hash(v) => v.len(),
            Self::List(v) | Self::Set(v) => v.len(),
            Self::ZSet(v) => v.len(),
            Self::Stream(v) => v.len(),
        }
    }
    #[cfg(test)]
    pub fn normalize(&mut self) {
        match self {
            Self::Set(v) => {
                v.sort();
                v.dedup();
            }
            Self::ZSet(v) => v.sort_by(|a, b| a.member.cmp(&b.member)),
            _ => {}
        }
    }
    pub fn edit_item(
        &mut self,
        locator: Option<&str>,
        field: &str,
        value: &str,
    ) -> Result<(), String> {
        match self {
            Self::Hash(values) => {
                if field.is_empty() {
                    return Err("필드 이름을 입력하세요.".into());
                }
                if locator != Some(field) && values.contains_key(field) {
                    return Err("같은 이름의 필드가 이미 있습니다.".into());
                }
                if let Some(old) = locator {
                    values.remove(old);
                }
                values.insert(field.into(), value.into());
            }
            Self::List(values) => {
                if let Some(index) = locator {
                    let index: usize = index
                        .parse()
                        .map_err(|_| "항목 인덱스가 올바르지 않습니다.")?;
                    let item = values.get_mut(index).ok_or("항목을 다시 조회하세요.")?;
                    *item = value.into();
                } else {
                    values.push(value.into());
                }
            }
            Self::Set(values) => {
                if locator != Some(value) && values.iter().any(|v| v == value) {
                    return Err("이미 존재하는 멤버입니다.".into());
                }
                if let Some(old) = locator {
                    values.retain(|v| v != old);
                }
                values.push(value.into());
                values.sort();
                values.dedup();
            }
            Self::ZSet(values) => {
                if locator != Some(field) && values.iter().any(|v| v.member == field) {
                    return Err("이미 존재하는 멤버입니다.".into());
                }
                let score: f64 = value.parse().map_err(|_| "점수에는 숫자를 입력하세요.")?;
                if score.is_nan() {
                    return Err("NaN은 점수로 사용할 수 없습니다.".into());
                }
                if let Some(old) = locator {
                    values.retain(|v| v.member != old);
                }
                values.push(ScoredMember {
                    member: field.into(),
                    score: value.into(),
                });
            }
            _ => return Err("표에서 편집할 수 없는 자료형입니다.".into()),
        }
        if self.count() > MAX_ITEMS {
            return Err(format!("최대 {MAX_ITEMS}개까지 편집할 수 있습니다."));
        }
        Ok(())
    }

    pub fn remove_item(&mut self, locator: &str) -> Result<(), String> {
        if self.count() <= 1 {
            return Err("마지막 항목입니다. 키를 제거하려면 키 삭제를 사용하세요.".into());
        }
        match self {
            Self::Hash(values) => {
                values.remove(locator);
            }
            Self::List(values) => {
                let index: usize = locator.parse().map_err(|_| "인덱스가 올바르지 않습니다.")?;
                if index >= values.len() {
                    return Err("항목을 다시 조회하세요.".into());
                }
                values.remove(index);
            }
            Self::Set(values) => values.retain(|value| value != locator),
            Self::ZSet(values) => values.retain(|value| value.member != locator),
            _ => return Err("표에서 제거할 수 없는 자료형입니다.".into()),
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn equivalent(&self, other: &Self) -> bool {
        let mut a = self.clone();
        let mut b = other.clone();
        a.normalize();
        b.normalize();
        a == b
    }
    pub fn parse(kind: Kind, text: &str) -> Result<Self, String> {
        if text.len() > MAX_VALUE_BYTES {
            return Err("편집 가능한 값의 최대 크기는 2 MiB입니다.".into());
        }
        let invalid = |e: serde_json::Error| format!("JSON 형식을 확인하세요: {e}");
        let data = match kind {
            Kind::String => Self::String(text.to_owned()),
            Kind::Hash => {
                let values: BTreeMap<String, String> =
                    serde_json::from_str(text).map_err(invalid)?;
                if values.is_empty() {
                    return Err("Hash에는 한 개 이상의 필드가 필요합니다. 키 삭제는 삭제 버튼을 사용하세요.".into());
                }
                Self::Hash(values)
            }
            Kind::List | Kind::Set => {
                let mut values: Vec<String> = serde_json::from_str(text).map_err(invalid)?;
                if values.is_empty() {
                    return Err("한 개 이상의 문자열 항목을 입력하세요.".into());
                }
                if kind == Kind::Set {
                    values.sort();
                    values.dedup();
                    Self::Set(values)
                } else {
                    Self::List(values)
                }
            }
            Kind::ZSet => {
                let values: Vec<ScoredMember> = serde_json::from_str(text).map_err(invalid)?;
                if values.is_empty() {
                    return Err("한 개 이상의 멤버를 입력하세요.".into());
                }
                let mut members = BTreeSet::new();
                for value in &values {
                    if !members.insert(&value.member) {
                        return Err(format!("중복 멤버입니다: {}", value.member));
                    }
                    let score = value
                        .score
                        .parse::<f64>()
                        .map_err(|_| "score에는 숫자 문자열을 입력하세요.".to_owned())?;
                    if score.is_nan() {
                        return Err("score에는 NaN을 사용할 수 없습니다.".into());
                    }
                }
                Self::ZSet(values)
            }
            Kind::Stream => return Err("Stream은 항목 추가·삭제 버튼으로 편집합니다.".into()),
            Kind::Other => return Err("이 자료형은 읽기 전용입니다.".into()),
        };
        if kind != Kind::String && data.count() > MAX_ITEMS {
            return Err(format!(
                "한 번에 편집할 수 있는 최대 항목 수는 {MAX_ITEMS}개입니다."
            ));
        }
        Ok(data)
    }
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    pub key: String,
    pub data: Data,
    pub ttl_ms: i64,
    pub loaded_at: SystemTime,
    pub total_items: usize,
    pub limited: bool,
    pub binary: bool,
}

impl Snapshot {
    pub fn editable(&self) -> bool {
        !self.limited
            && !self.binary
            && !matches!(self.data, Data::Stream(_) | Data::Unsupported(_))
    }
    pub fn ttl_now(&self) -> i64 {
        if self.ttl_ms < 0 {
            self.ttl_ms
        } else {
            (self.ttl_ms - self.loaded_at.elapsed().unwrap_or_default().as_millis() as i64).max(0)
        }
    }
    #[cfg(test)]
    pub fn expiration(&self) -> Option<SystemTime> {
        (self.ttl_ms >= 0).then(|| self.loaded_at + Duration::from_millis(self.ttl_ms as u64))
    }
}

#[derive(Debug, Clone, Default)]
pub struct ScanPage {
    pub keys: Vec<KeySummary>,
    pub cursor: u64,
    pub skipped_binary: usize,
}

pub fn format_ttl(ms: i64) -> String {
    match ms {
        -2 => "만료됨".into(),
        -1 => "없음".into(),
        value if value <= 0 => "만료됨".into(),
        value => {
            let seconds = value / 1_000;
            if seconds >= 86_400 {
                format!("{}일 {}시간", seconds / 86_400, seconds % 86_400 / 3_600)
            } else if seconds >= 3_600 {
                format!("{}시간 {}분", seconds / 3_600, seconds % 3_600 / 60)
            } else if seconds >= 60 {
                format!("{}분 {}초", seconds / 60, seconds % 60)
            } else {
                format!("{seconds}초")
            }
        }
    }
}

pub fn format_bytes(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MiB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0)
    } else {
        format!("{bytes} B")
    }
}

#[cfg(test)]
pub fn unix_millis(time: SystemTime) -> i64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn collections_reject_destructive_or_ambiguous_edits() {
        assert!(Data::parse(Kind::Hash, "{}").is_err());
        assert!(Data::parse(Kind::List, "[]").is_err());
        assert!(Data::parse(Kind::Hash, r#"{"field":42}"#).is_err());
        assert!(Data::parse(Kind::ZSet, r#"[{"member":"a","score":"NaN"}]"#).is_err());
        assert!(
            Data::parse(
                Kind::ZSet,
                r#"[{"member":"a","score":"1"},{"member":"a","score":"2"}]"#
            )
            .is_err()
        );
    }
    #[test]
    fn set_order_does_not_create_a_conflict_but_list_order_does() {
        assert!(
            Data::Set(vec!["a".into(), "b".into()])
                .equivalent(&Data::Set(vec!["b".into(), "a".into()]))
        );
        assert!(
            !Data::List(vec!["a".into(), "b".into()])
                .equivalent(&Data::List(vec!["b".into(), "a".into()]))
        );
    }
    #[test]
    fn string_values_are_preserved_byte_for_byte() {
        let value = "  {\"value\": 1}\r\n";
        assert_eq!(
            Data::parse(Kind::String, value).unwrap().editor_text(),
            value
        );
    }
    #[test]
    fn ttl_is_an_absolute_expiration_not_a_fresh_duration() {
        let snapshot = Snapshot {
            key: "k".into(),
            data: Data::String("v".into()),
            ttl_ms: 10_000,
            loaded_at: SystemTime::now() - Duration::from_secs(4),
            total_items: 1,
            limited: false,
            binary: false,
        };
        assert!(snapshot.ttl_now() <= 6_000);
        assert!(
            snapshot
                .expiration()
                .unwrap()
                .duration_since(SystemTime::now())
                .unwrap()
                .as_secs()
                <= 6
        );
    }
}
