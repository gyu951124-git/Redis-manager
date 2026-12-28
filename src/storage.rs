use crate::model::Profile;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::PathBuf};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub profiles: Vec<Profile>,
    pub favorites: BTreeMap<String, Vec<String>>,
}

fn settings_path() -> Result<PathBuf, String> {
    if let Some(directory) = std::env::var_os("REDIS_MANAGER_CONFIG_DIR") {
        return Ok(PathBuf::from(directory).join("settings.json"));
    }
    let dirs = ProjectDirs::from("com", "Personal", "RedisManager")
        .ok_or("Windows 사용자 설정 폴더를 찾을 수 없습니다.")?;
    Ok(dirs.config_dir().join("settings.json"))
}

impl Settings {
    pub fn load() -> Result<Self, String> {
        let path = settings_path()?;
        match fs::read_to_string(&path) {
            Ok(text) => {
                let mut settings: Self = serde_json::from_str(&text)
                    .map_err(|e| format!("설정 파일을 읽지 못했습니다: {e}"))?;
                for profile in &mut settings.profiles {
                    profile.read_only = true;
                }
                settings.favorites.remove("demo");
                Ok(settings)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(format!("설정 파일을 읽지 못했습니다: {e}")),
        }
    }
    pub fn save(&self) -> Result<(), String> {
        let path = settings_path()?;
        fs::create_dir_all(path.parent().ok_or("설정 경로가 올바르지 않습니다.")?)
            .map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, text).map_err(|e| format!("설정을 저장하지 못했습니다: {e}"))?;
        fs::rename(temporary, path).map_err(|e| format!("설정을 저장하지 못했습니다: {e}"))
    }
    pub fn upsert(&mut self, mut profile: Profile) {
        profile.read_only = true;
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
    }
    pub fn remove_profile(&mut self, id: &str) {
        self.profiles.retain(|profile| profile.id != id);
        let prefix = format!("{id}:");
        self.favorites
            .retain(|scope, _| !scope.starts_with(&prefix));
    }
    pub fn remove_favorite(&mut self, scope: &str, key: &str) {
        if let Some(keys) = self.favorites.get_mut(scope) {
            keys.retain(|value| value != key);
            if keys.is_empty() {
                self.favorites.remove(scope);
            }
        }
    }
    pub fn clear_favorites(&mut self, scope: &str) {
        self.favorites.remove(scope);
    }
}

pub fn read_password(id: &str) -> Result<String, String> {
    match keyring::Entry::new("RedisManager", id)
        .map_err(|e| e.to_string())?
        .get_password()
    {
        Ok(value) => Ok(value),
        Err(keyring::Error::NoEntry) => Ok(String::new()),
        Err(e) => Err(format!("Windows 자격 증명을 읽지 못했습니다: {e}")),
    }
}

pub fn store_password(id: &str, password: &str, remember: bool) -> Result<(), String> {
    let entry = keyring::Entry::new("RedisManager", id).map_err(|e| e.to_string())?;
    if remember {
        entry
            .set_password(password)
            .map_err(|e| format!("비밀번호를 저장하지 못했습니다: {e}"))
    } else {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(format!("저장된 비밀번호를 지우지 못했습니다: {e}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn profile_format_does_not_contain_credentials() {
        let profile = Profile {
            id: "1".into(),
            name: "dev".into(),
            host: "localhost".into(),
            port: 6379,
            username: "default".into(),
            db: 0,
            remember_password: true,
            read_only: false,
        };
        let json = serde_json::to_value(profile).unwrap();
        assert!(json.get("password").is_none());
    }

    #[test]
    fn deleting_a_profile_removes_only_its_own_db_favorites() {
        let profile = |id: &str| Profile {
            id: id.into(),
            name: id.into(),
            host: "localhost".into(),
            port: 6379,
            username: String::new(),
            db: 0,
            remember_password: false,
            read_only: false,
        };
        let mut settings = Settings::default();
        settings.upsert(profile("1"));
        settings.upsert(profile("10"));
        assert!(settings.profiles.iter().all(|profile| profile.read_only));
        for scope in ["1:0", "1:3", "10:0", "demo"] {
            settings.favorites.insert(scope.into(), vec!["key".into()]);
        }
        settings.remove_profile("1");
        assert_eq!(settings.profiles.len(), 1);
        assert_eq!(settings.profiles[0].id, "10");
        assert!(!settings.favorites.contains_key("1:0"));
        assert!(!settings.favorites.contains_key("1:3"));
        assert!(settings.favorites.contains_key("10:0"));
        assert!(settings.favorites.contains_key("demo"));
    }

    #[test]
    fn clearing_favorite_records_preserves_other_connections_and_databases() {
        let mut settings = Settings::default();
        settings
            .favorites
            .insert("a:0".into(), vec!["first".into(), "second".into()]);
        settings
            .favorites
            .insert("a:1".into(), vec!["first".into()]);
        settings
            .favorites
            .insert("b:0".into(), vec!["first".into()]);
        settings.remove_favorite("a:0", "first");
        assert_eq!(settings.favorites["a:0"], vec!["second"]);
        settings.clear_favorites("a:0");
        assert!(!settings.favorites.contains_key("a:0"));
        assert_eq!(settings.favorites["a:1"], vec!["first"]);
        assert_eq!(settings.favorites["b:0"], vec!["first"]);
    }
}
