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
                serde_json::from_str(&text).map_err(|e| format!("설정 파일을 읽지 못했습니다: {e}"))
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
    pub fn upsert(&mut self, profile: Profile) {
        if let Some(existing) = self.profiles.iter_mut().find(|p| p.id == profile.id) {
            *existing = profile;
        } else {
            self.profiles.push(profile);
        }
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
}
