use crate::{
    backend::Backend,
    database::DatabaseCatalog,
    model::*,
    storage::{self, Settings},
    ui,
};
use iced::{
    Element, Subscription, Task,
    widget::{pane_grid, text_editor},
};
use std::{
    collections::{BTreeMap, VecDeque},
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pane {
    Connections,
    Keys,
    Editor,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_metadata_from_old_connections_or_requests_is_ignored() {
        let (mut app, _) = App::new();
        app.connect_id = 2;
        app.databases_id = 10;
        app.databases_loading = true;
        let catalog = DatabaseCatalog {
            total_databases: Some(32),
            ..Default::default()
        };
        let _ = app.update(Message::DatabasesLoaded(1, 10, Ok(catalog.clone())));
        let _ = app.update(Message::DatabasesLoaded(2, 9, Ok(catalog.clone())));
        assert!(app.databases.total_databases.is_none() && app.databases_loading);
        let _ = app.update(Message::DatabasesLoaded(2, 10, Ok(catalog)));
        assert_eq!(app.databases.total_databases, Some(32));
        assert!(!app.databases_loading);
    }

    #[test]
    fn scanned_keys_use_lexical_name_order_after_type_filtering() {
        let (mut app, _) = App::new();
        app.filter = Filter::Type(Kind::Hash);
        app.scan_id = 7;
        let page = ScanPage {
            keys: ["key:2", "key:10", "key:1"]
                .into_iter()
                .map(|key| KeySummary {
                    key: key.into(),
                    kind: Kind::Hash,
                    ttl_ms: -1,
                })
                .collect(),
            ..Default::default()
        };
        let _ = app.update(Message::Scanned(7, Ok(page)));
        assert_eq!(
            app.keys
                .iter()
                .map(|key| key.key.as_str())
                .collect::<Vec<_>>(),
            ["key:1", "key:10", "key:2"]
        );
    }

    #[test]
    fn startup_has_no_demo_data_or_network_work() {
        let (mut app, _) = App::new();
        assert!(matches!(app.backend, Backend::Disconnected));
        assert!(app.profile.is_none());
        assert!(app.tabs.is_empty() && app.keys.is_empty() && app.recent.is_empty());
        assert!(app.favorites().is_empty());
        assert!(!app.scanning && !app.connecting && app.loading_key.is_none());
        let _ = app.update(Message::RunConsole);
        assert!(!app.console_working);
    }

    #[test]
    fn clearing_recent_records_does_not_restore_them_from_a_pending_load() {
        let (mut app, _) = App::new();
        app.recent = VecDeque::from(["first".into(), "second".into()]);
        let _ = app.update(Message::RemoveRecent("first".into()));
        assert_eq!(app.recent, VecDeque::from([String::from("second")]));
        let pending_epoch = app.recent_epoch;
        app.load_id = 42;
        let _ = app.update(Message::ClearRecent);
        let snapshot = Snapshot {
            key: "first".into(),
            data: Data::String("unchanged".into()),
            ttl_ms: -1,
            loaded_at: SystemTime::now(),
            total_items: 9,
            limited: false,
            binary: false,
        };
        let _ = app.update(Message::Loaded(42, pending_epoch, Ok(snapshot.clone())));
        assert!(app.recent.is_empty());
        assert_eq!(app.tab().unwrap().snapshot.data, snapshot.data);
    }

    #[test]
    fn profile_validation_does_not_require_a_reachable_server() {
        let draft = ConnectionDraft {
            id: "offline".into(),
            name: "접속 전 등록".into(),
            host: "server.invalid".into(),
            port: "6399".into(),
            username: String::new(),
            password: String::new(),
            db: "3".into(),
            remember: false,
        };
        let profile = draft.profile().unwrap();
        assert_eq!(profile.host, "server.invalid");
        assert_eq!(profile.db, 3);
        assert!(profile.read_only);
    }

    #[test]
    fn old_profiles_and_stale_edit_actions_cannot_enable_writes() {
        let (mut app, _) = App::new();
        assert!(app.read_only);
        // Defense against a stale state from the former editable application.
        app.read_only = false;
        assert!(!app.can_edit());
        for message in [
            Message::OpenNewKey,
            Message::Save,
            Message::Delete,
            Message::ApplyTtl,
            Message::StreamAdd,
        ] {
            let _ = app.update(message);
            assert!(app.modal.is_none());
            assert!(!app.working);
        }
    }

    #[test]
    fn deleting_a_saved_connection_can_be_cancelled() {
        let (mut app, _) = App::new();
        let profile = Profile {
            id: "cancel-test".into(),
            name: "테스트".into(),
            host: "localhost".into(),
            port: 6379,
            username: String::new(),
            db: 0,
            remember_password: false,
            read_only: true,
        };
        app.settings.upsert(profile);
        let _ = app.update(Message::RequestDeleteConnection("cancel-test".into()));
        assert!(matches!(app.modal, Some(Modal::DeleteConnection(_))));
        let _ = app.update(Message::ModalClose);
        assert!(app.modal.is_none());
        assert!(app.settings.profiles.iter().any(|p| p.id == "cancel-test"));
    }

    #[test]
    fn leaving_a_connection_clears_queries_and_ignores_pending_results() {
        let (mut app, _) = App::new();
        app.console_input = "GET previous:key".into();
        app.console_output = "previous value".into();
        app.recent.push_back("previous:key".into());
        let scan_id = app.scan_id;
        let load_id = app.load_id;
        app.reset_workspace();
        assert!(app.tabs.is_empty() && app.recent.is_empty());
        assert!(app.console_input.is_empty());
        assert!(!app.console_output.contains("previous"));
        assert!(app.scan_id > scan_id && app.load_id > load_id);
        app.keys.push(KeySummary {
            key: "previous:key".into(),
            kind: Kind::String,
            ttl_ms: -1,
        });
        let _ = app.navigation(Navigation::Disconnect, true);
        assert!(matches!(app.backend, Backend::Disconnected));
        assert!(app.keys.is_empty() && app.tabs.is_empty() && app.profile.is_none());
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Filter {
    All,
    Type(Kind),
}
impl Filter {
    pub const ALL: [Self; 7] = [
        Self::All,
        Self::Type(Kind::String),
        Self::Type(Kind::Hash),
        Self::Type(Kind::List),
        Self::Type(Kind::Set),
        Self::Type(Kind::ZSet),
        Self::Type(Kind::Stream),
    ];
    pub fn kind(self) -> Option<Kind> {
        if let Self::Type(kind) = self {
            Some(kind)
        } else {
            None
        }
    }
}
impl std::fmt::Display for Filter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::All => f.write_str("모든 자료형"),
            Self::Type(kind) => kind.fmt(f),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewMode {
    Json,
    Raw,
    Table,
    Diff,
}

pub struct EditorTab {
    pub snapshot: Snapshot,
    pub content: text_editor::Content,
    pub baseline: String,
    pub mode: ViewMode,
    pub undo: VecDeque<String>,
    pub redo: VecDeque<String>,
    pub data_page: usize,
    last_history: Instant,
}
impl EditorTab {
    pub fn new(snapshot: Snapshot) -> Self {
        let content = text_editor::Content::with_text(&snapshot.data.editor_text());
        let baseline = content.text();
        let mode = if matches!(snapshot.data, Data::String(_)) {
            if serde_json::from_str::<serde_json::Value>(&baseline).is_ok() {
                ViewMode::Json
            } else {
                ViewMode::Raw
            }
        } else {
            ViewMode::Table
        };
        Self {
            snapshot,
            content,
            baseline,
            mode,
            undo: VecDeque::new(),
            redo: VecDeque::new(),
            data_page: 0,
            last_history: Instant::now() - Duration::from_secs(1),
        }
    }
    pub fn dirty(&self) -> bool {
        self.content.text() != self.baseline
    }
    fn record_undo(&mut self, force: bool) {
        if force || self.last_history.elapsed() > Duration::from_millis(600) || self.undo.is_empty()
        {
            self.undo.push_back(self.content.text());
            while self.undo.len() > 20
                || self.undo.iter().map(String::len).sum::<usize>() > 4 * 1024 * 1024
            {
                self.undo.pop_front();
            }
            self.last_history = Instant::now();
        }
        self.redo.clear();
    }
    pub fn replace_text(&mut self, value: &str) {
        self.record_undo(true);
        self.content = text_editor::Content::with_text(value);
    }
    pub fn draft_data(&self) -> Result<Data, String> {
        Data::parse(self.snapshot.data.kind(), &self.content.text())
    }
}

#[derive(Clone)]
pub struct ConnectionDraft {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: String,
    pub username: String,
    pub password: String,
    pub db: String,
    pub remember: bool,
}
impl ConnectionDraft {
    pub fn profile(&self) -> Result<Profile, String> {
        let profile = Profile {
            id: self.id.clone(),
            name: self.name.trim().into(),
            host: self.host.trim().into(),
            port: self
                .port
                .parse()
                .map_err(|_| "포트는 1~65535 사이의 숫자여야 합니다.")?,
            username: self.username.clone(),
            db: self
                .db
                .parse()
                .map_err(|_| "DB 번호는 0 이상의 정수여야 합니다.")?,
            remember_password: self.remember,
            read_only: true,
        };
        profile.validate()?;
        Ok(profile)
    }
}

pub struct NewKeyDraft {
    pub key: String,
    pub kind: Kind,
    pub ttl: String,
    pub content: text_editor::Content,
}

pub struct CollectionDraft {
    pub locator: Option<String>,
    pub field: String,
    pub value: text_editor::Content,
}

pub enum Modal {
    Connection(ConnectionDraft),
    DeleteConnection(Profile),
    NewKey(NewKeyDraft),
    ConfirmSave,
    DeleteKey,
    Ttl(String),
    Discard(Navigation),
    StreamAdd(text_editor::Content),
    StreamDelete(String),
    CollectionItem(CollectionDraft),
    Help,
}

#[derive(Debug, Clone)]
pub enum Navigation {
    Disconnect,
    Connect(Profile),
    Db(u32),
    CloseTab(usize),
    Reload,
    Quit,
}

#[derive(Debug, Clone, Copy)]
pub enum ConnectionField {
    Name,
    Host,
    Port,
    Username,
    Password,
    Db,
}

#[derive(Debug, Clone)]
pub enum Message {
    Query(String),
    Search,
    MoreKeys,
    CancelSearch,
    Filter(Filter),
    Page(i32),
    Scanned(u64, Result<ScanPage, String>),
    OpenKey(String),
    Loaded(u64, u64, Result<Snapshot, String>),
    ActivateTab(usize),
    CloseTab(usize),
    Editor(text_editor::Action),
    Mode(ViewMode),
    DataPage(i32),
    EditItem(Option<String>),
    ItemField(String),
    ItemValue(text_editor::Action),
    ApplyItem,
    RemoveItem(String),
    FormatJson,
    Revert,
    RequestSave,
    Save,
    Written(Result<Snapshot, String>),
    CopyKey,
    CopyValue,
    ToggleFavorite,
    RemoveFavorite(String, String),
    ClearFavorites(String),
    RemoveRecent(String),
    ClearRecent,
    OpenConnection(Option<Profile>),
    ConnectionInput(ConnectionField, String),
    Remember(bool),
    RequestDeleteConnection(String),
    DeleteConnection,
    SubmitConnection(bool),
    SaveConnection,
    Connected(u64, Profile, bool, Result<Backend, String>),
    ConnectSaved(Profile),
    Db(u32),
    OpenNewKey,
    RefreshDatabases,
    DatabasesLoaded(u64, u64, Result<DatabaseCatalog, String>),
    DbJumpInput(String),
    GoDb,
    NewKeyName(String),
    NewKeyKind(Kind),
    NewKeyTtl(String),
    NewKeyEditor(text_editor::Action),
    CreateKey,
    OpenTtl,
    TtlInput(String),
    ApplyTtl,
    RequestDelete,
    Delete,
    Deleted(String, Result<(), String>),
    ModalClose,
    ConfirmDiscard,
    Reload,
    PaneResized(pane_grid::ResizeEvent),
    ToggleConsole,
    ConsoleInput(String),
    RunConsole,
    ConsoleResult(Result<String, String>),
    ValueFind(String),
    FindNext,
    FocusQuery,
    FocusValueFind,
    StreamAdd,
    StreamEditor(text_editor::Action),
    SubmitStreamEntry,
    StreamDelete(String),
    ConfirmStreamDelete,
    Help,
    DismissNotice,
    Tick,
    Quit,
}

pub struct App {
    pub panes: pane_grid::State<Pane>,
    pub settings: Settings,
    pub backend: Backend,
    pub profile: Option<Profile>,
    pub read_only: bool,
    pub db: u32,
    pub databases: DatabaseCatalog,
    pub databases_loading: bool,
    databases_id: u64,
    pub db_jump: String,
    pub query: String,
    pub filter: Filter,
    pub keys: Vec<KeySummary>,
    pub key_page: usize,
    pub scan_cursor: u64,
    pub scan_complete: bool,
    pub scanning: bool,
    scan_id: u64,
    load_id: u64,
    connect_id: u64,
    pub loading_key: Option<String>,
    pub tabs: Vec<EditorTab>,
    pub active_tab: usize,
    pub working: bool,
    pub connecting: bool,
    pub modal: Option<Modal>,
    pub modal_error: Option<String>,
    pub notice: Option<(String, bool, Instant)>,
    pub recent: VecDeque<String>,
    recent_epoch: u64,
    pub console_open: bool,
    pub console_input: String,
    pub console_output: String,
    pub console_working: bool,
    pub find: String,
    pub find_message: String,
    find_offset: usize,
}

impl App {
    pub fn new() -> (Self, Task<Message>) {
        let (mut panes, left) = pane_grid::State::new(Pane::Connections);
        let (middle, first_split) = panes
            .split(pane_grid::Axis::Vertical, left, Pane::Keys)
            .unwrap();
        let (_, second_split) = panes
            .split(pane_grid::Axis::Vertical, middle, Pane::Editor)
            .unwrap();
        panes.resize(first_split, 0.18);
        panes.resize(second_split, 0.35);
        let (settings, load_error) = match Settings::load() {
            Ok(settings) => (settings, None),
            Err(error) => (Settings::default(), Some(error)),
        };
        let mut app = Self {
            panes,
            settings,
            backend: Backend::Disconnected,
            profile: None,
            read_only: true,
            db: 0,
            databases: DatabaseCatalog::default(),
            databases_loading: false,
            databases_id: 0,
            db_jump: "0".into(),
            query: "*".into(),
            filter: Filter::All,
            keys: Vec::new(),
            key_page: 0,
            scan_cursor: 0,
            scan_complete: false,
            scanning: false,
            scan_id: 0,
            load_id: 0,
            connect_id: 0,
            loading_key: None,
            tabs: Vec::new(),
            active_tab: 0,
            working: false,
            connecting: false,
            modal: None,
            modal_error: None,
            notice: None,
            recent: VecDeque::new(),
            recent_epoch: 0,
            console_open: false,
            console_input: String::new(),
            console_output: "서버에 연결한 뒤 조회 명령을 실행하세요.".into(),
            console_working: false,
            find: String::new(),
            find_message: String::new(),
            find_offset: 0,
        };
        if let Some(error) = load_error {
            app.notify(error, true);
        }
        (app, Task::none())
    }

    pub fn view(&self) -> Element<'_, Message> {
        ui::view(self)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            iced::window::close_requests().map(|_| Message::Quit),
            iced::event::listen_with(|event, _, _| {
                if let iced::Event::Keyboard(iced::keyboard::Event::KeyPressed {
                    key,
                    modifiers,
                    ..
                }) = event
                {
                    if modifiers.control()
                        && let iced::keyboard::Key::Character(c) = key.as_ref()
                    {
                        return match c.to_ascii_lowercase().as_str() {
                            "f" => Some(Message::FocusValueFind),
                            "l" => Some(Message::FocusQuery),
                            _ => None,
                        };
                    }
                    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::F5) {
                        return Some(Message::Reload);
                    }
                    if key == iced::keyboard::Key::Named(iced::keyboard::key::Named::Escape) {
                        return Some(Message::ModalClose);
                    }
                }
                None
            }),
        ])
    }

    pub fn tab(&self) -> Option<&EditorTab> {
        self.tabs.get(self.active_tab)
    }
    pub fn name(&self) -> &str {
        self.profile
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("연결 안 됨")
    }
    pub fn scope(&self) -> String {
        self.profile
            .as_ref()
            .map(|p| format!("{}:{}", p.id, self.db))
            .unwrap_or("disconnected".into())
    }
    pub fn favorites(&self) -> Vec<String> {
        if self.profile.is_none() {
            return Vec::new();
        }
        self.settings
            .favorites
            .get(&self.scope())
            .cloned()
            .unwrap_or_default()
    }
    pub fn can_edit(&self) -> bool {
        false
    }
    fn notify(&mut self, text: impl Into<String>, is_error: bool) {
        self.notice = Some((text.into(), is_error, Instant::now()));
    }
    fn writable(&mut self) -> bool {
        self.notify(
            "이 앱은 조회 전용입니다. 데이터와 TTL을 변경할 수 없습니다.",
            true,
        );
        false
    }
    fn error(&mut self, error: String) {
        if self.modal.is_some() {
            self.modal_error = Some(error);
        } else {
            self.notify(error, true);
        }
    }
    fn show_modal(&mut self, modal: Modal) {
        self.modal = Some(modal);
        self.modal_error = None;
    }

    fn persist_profile(&mut self, profile: Profile, password: Option<&str>) -> Result<(), String> {
        let mut settings = self.settings.clone();
        settings.upsert(profile.clone());
        if let Some(password) = password {
            storage::store_password(&profile.id, password, profile.remember_password)?;
        }
        settings.save()?;
        self.settings = settings;
        Ok(())
    }

    fn persist_favorites(&mut self, settings: Settings) {
        match settings.save() {
            Ok(()) => self.settings = settings,
            Err(error) => self.notify(error, true),
        }
    }

    fn refresh_databases(&mut self) -> Task<Message> {
        if !self.backend.is_connected() || self.connecting || self.databases_loading {
            return Task::none();
        }
        self.databases_id += 1;
        self.databases_loading = true;
        let id = self.databases_id;
        let connection_id = self.connect_id;
        let backend = self.backend.clone();
        let current = self.db;
        let known_count = self.databases.total_databases;
        Task::perform(
            async move { backend.databases(current, known_count).await },
            move |result| Message::DatabasesLoaded(connection_id, id, result),
        )
    }

    fn search(&mut self, reset: bool) -> Task<Message> {
        if !self.backend.is_connected() {
            self.notify("먼저 Redis 연결을 선택하세요.", true);
            return Task::none();
        }
        if reset {
            self.keys.clear();
            self.scan_cursor = 0;
            self.scan_complete = false;
            self.key_page = 0;
        }
        if self.query.len() > 1024 {
            self.notify("검색 패턴은 1,024바이트 이내로 입력하세요.", true);
            return Task::none();
        }
        self.scan_id += 1;
        let id = self.scan_id;
        self.scanning = true;
        let backend = self.backend.clone();
        let pattern = if self.query.is_empty() {
            "*".into()
        } else {
            self.query.clone()
        };
        let cursor = self.scan_cursor;
        let filter = self.filter.kind();
        Task::perform(
            async move { backend.scan(pattern, cursor, filter).await },
            move |r| Message::Scanned(id, r),
        )
    }

    fn open_key(&mut self, key: String) -> Task<Message> {
        if !self.backend.is_connected() {
            self.notify("먼저 Redis 연결을 선택하세요.", true);
            return Task::none();
        }
        if self.working {
            return Task::none();
        }
        if let Some(index) = self.tabs.iter().position(|t| t.snapshot.key == key) {
            self.load_id += 1;
            self.loading_key = None;
            self.active_tab = index;
            return Task::none();
        }
        if self.tabs.len() >= 8 {
            if let Some(index) = self.tabs.iter().position(|t| !t.dirty()) {
                self.tabs.remove(index);
                self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
            } else {
                self.notify(
                    "열린 탭 8개가 모두 수정 중입니다. 저장하거나 탭을 닫아주세요.",
                    true,
                );
                return Task::none();
            }
        }
        self.load_id += 1;
        let id = self.load_id;
        let recent_epoch = self.recent_epoch;
        self.loading_key = Some(key.clone());
        let backend = self.backend.clone();
        Task::perform(async move { backend.load(key).await }, move |r| {
            Message::Loaded(id, recent_epoch, r)
        })
    }

    fn navigation(&mut self, action: Navigation, confirmed: bool) -> Task<Message> {
        if self.working || self.connecting || self.console_working {
            return Task::none();
        }
        let dirty = match &action {
            Navigation::CloseTab(index) => self.tabs.get(*index).is_some_and(EditorTab::dirty),
            Navigation::Reload => self.tab().is_some_and(EditorTab::dirty),
            _ => self.tabs.iter().any(EditorTab::dirty),
        };
        if dirty && !confirmed {
            self.show_modal(Modal::Discard(action));
            return Task::none();
        }
        match action {
            Navigation::Disconnect => {
                self.backend = Backend::Disconnected;
                self.profile = None;
                self.read_only = true;
                self.db = 0;
                self.databases = DatabaseCatalog::default();
                self.db_jump = "0".into();
                self.reset_workspace();
                self.keys.clear();
                self.scan_cursor = 0;
                self.scan_complete = false;
                self.key_page = 0;
                self.query = "*".into();
                Task::none()
            }
            Navigation::Connect(profile) => {
                let password = if profile.remember_password {
                    match storage::read_password(&profile.id) {
                        Ok(p) => p,
                        Err(e) => {
                            self.notify(e, true);
                            return Task::none();
                        }
                    }
                } else {
                    String::new()
                };
                self.show_connection(Some(profile.clone()), password.clone());
                if !profile.remember_password {
                    return Task::none();
                }
                self.connect(profile, password, false)
            }
            Navigation::Db(db) => {
                let Some(mut profile) = self.profile.clone() else {
                    self.notify("먼저 Redis 연결을 선택하세요.", false);
                    return Task::none();
                };
                let password = match &self.backend {
                    Backend::Live { client, .. } => client
                        .get_connection_info()
                        .redis_settings()
                        .password()
                        .unwrap_or("")
                        .to_owned(),
                    _ => String::new(),
                };
                profile.db = db;
                self.connect(profile, password, false)
            }
            Navigation::CloseTab(index) => {
                if index < self.tabs.len() {
                    self.tabs.remove(index);
                    self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
                }
                Task::none()
            }
            Navigation::Reload => {
                if let Some(tab) = self.tab() {
                    let key = tab.snapshot.key.clone();
                    self.tabs.remove(self.active_tab);
                    self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
                    self.open_key(key)
                } else {
                    self.search(true)
                }
            }
            Navigation::Quit => iced::exit(),
        }
    }

    fn reset_workspace(&mut self) {
        self.databases_id += 1;
        self.databases_loading = false;
        self.scan_id += 1;
        self.load_id += 1;
        self.loading_key = None;
        self.scanning = false;
        self.tabs.clear();
        self.active_tab = 0;
        self.recent.clear();
        self.recent_epoch += 1;
        self.filter = Filter::All;
        self.find.clear();
        self.find_message.clear();
        self.console_input.clear();
        self.console_output = "명령어를 입력하세요. 예: PING".into();
    }
    fn show_connection(&mut self, profile: Option<Profile>, password: String) {
        let draft = if let Some(p) = profile {
            ConnectionDraft {
                id: p.id,
                name: p.name,
                host: p.host,
                port: p.port.to_string(),
                username: p.username,
                password,
                db: p.db.to_string(),
                remember: p.remember_password,
            }
        } else {
            ConnectionDraft {
                id: format!(
                    "{}",
                    SystemTime::now()
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_nanos()
                ),
                name: String::new(),
                host: "127.0.0.1".into(),
                port: "6379".into(),
                username: String::new(),
                password: String::new(),
                db: "0".into(),
                remember: false,
            }
        };
        self.show_modal(Modal::Connection(draft));
    }
    fn connect(&mut self, profile: Profile, password: String, test_only: bool) -> Task<Message> {
        self.databases_id += 1;
        self.databases_loading = false;
        self.connecting = true;
        self.modal_error = None;
        self.connect_id += 1;
        let id = self.connect_id;
        Task::perform(
            async move {
                Backend::connect(profile.clone(), password)
                    .await
                    .map(|b| (profile, b))
            },
            move |r| match r {
                Ok((profile, backend)) => Message::Connected(id, profile, test_only, Ok(backend)),
                Err(error) => Message::Connected(
                    id,
                    Profile {
                        id: String::new(),
                        name: String::new(),
                        host: String::new(),
                        port: 6379,
                        username: String::new(),
                        db: 0,
                        remember_password: false,
                        read_only: true,
                    },
                    test_only,
                    Err(error),
                ),
            },
        )
    }
    fn write_task(
        &mut self,
        task: impl std::future::Future<Output = Result<Snapshot, String>> + Send + 'static,
    ) -> Task<Message> {
        self.working = true;
        self.modal = None;
        self.modal_error = None;
        Task::perform(task, Message::Written)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                if self
                    .notice
                    .as_ref()
                    .is_some_and(|n| n.2.elapsed() > Duration::from_secs(10))
                {
                    self.notice = None;
                }
            }
            Message::DismissNotice => self.notice = None,
            Message::Query(value) => self.query = value,
            Message::Search => {
                let search = self.search(true);
                let counts = self.refresh_databases();
                return Task::batch([search, counts]);
            }
            Message::MoreKeys => {
                if !self.scanning && !self.scan_complete && self.keys.len() < MAX_KEYS {
                    return self.search(false);
                }
            }
            Message::CancelSearch => {
                self.scan_id += 1;
                self.scanning = false;
                self.notify("검색을 중단했습니다. 불러온 결과는 유지됩니다.", false);
            }
            Message::Filter(filter) => {
                self.filter = filter;
                return self.search(true);
            }
            Message::Page(delta) => {
                let last = self.keys.len().saturating_sub(1) / PAGE_SIZE;
                self.key_page = (self.key_page as i32 + delta).clamp(0, last as i32) as usize;
            }
            Message::Scanned(id, result) => {
                if id != self.scan_id {
                    return Task::none();
                }
                self.scanning = false;
                match result {
                    Ok(page) => {
                        self.scan_cursor = page.cursor;
                        self.scan_complete = page.cursor == 0;
                        for key in page.keys {
                            if !self.keys.iter().any(|k| k.key == key.key)
                                && self.keys.len() < MAX_KEYS
                            {
                                self.keys.push(key);
                            }
                        }
                        self.keys.sort_by(|a, b| a.key.cmp(&b.key));
                        if self.keys.len() >= MAX_KEYS {
                            self.notify(
                                "키 5,000개를 불러왔습니다. 검색 패턴을 좁혀주세요.",
                                false,
                            );
                        }
                        if page.skipped_binary > 0 {
                            self.notify(
                                format!(
                                    "UTF-8이 아닌 키 {}개는 표시하지 않았습니다.",
                                    page.skipped_binary
                                ),
                                false,
                            );
                        }
                    }
                    Err(error) => self.notify(error, true),
                }
            }
            Message::OpenKey(key) => return self.open_key(key),
            Message::Loaded(id, recent_epoch, result) => {
                if id != self.load_id {
                    return Task::none();
                }
                self.loading_key = None;
                match result {
                    Ok(snapshot) => {
                        if recent_epoch == self.recent_epoch {
                            self.recent.retain(|key| key != &snapshot.key);
                            self.recent.push_front(snapshot.key.clone());
                            self.recent.truncate(6);
                        }
                        if let Some(index) = self
                            .tabs
                            .iter()
                            .position(|t| t.snapshot.key == snapshot.key)
                        {
                            self.active_tab = index;
                        } else {
                            self.tabs.push(EditorTab::new(snapshot));
                            self.active_tab = self.tabs.len() - 1;
                        }
                        self.find_message.clear();
                        self.find_offset = 0;
                    }
                    Err(error) => self.notify(error, true),
                }
            }
            Message::ActivateTab(index) => {
                if index < self.tabs.len() {
                    self.load_id += 1;
                    self.loading_key = None;
                    self.active_tab = index;
                    self.find_message.clear();
                    self.find_offset = 0;
                }
            }
            Message::CloseTab(index) => return self.navigation(Navigation::CloseTab(index), false),
            Message::Editor(action) => {
                let can_edit = self.can_edit();
                if let Some(tab) = self.tabs.get_mut(self.active_tab)
                    && (!action.is_edit() || can_edit)
                {
                    if action.is_edit() {
                        if tab.content.text().len() > MAX_VALUE_BYTES {
                            self.notify(
                                "편집 크기 제한을 초과했습니다. 되돌리기를 사용하세요.",
                                true,
                            );
                            return Task::none();
                        }
                        tab.record_undo(false);
                    }
                    tab.content.perform(action);
                }
            }
            Message::Mode(mode) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    tab.mode = mode;
                }
            }
            Message::DataPage(delta) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let last = tab.snapshot.data.count().saturating_sub(1) / PAGE_SIZE;
                    tab.data_page = (tab.data_page as i32 + delta).clamp(0, last as i32) as usize;
                }
            }
            Message::EditItem(locator) => {
                if !self.can_edit() {
                    return Task::none();
                }
                if let Some(tab) = self.tab() {
                    let data = match tab.draft_data() {
                        Ok(data) => data,
                        Err(error) => {
                            self.notify(error, true);
                            return Task::none();
                        }
                    };
                    let (field, value) = match (&data, locator.as_deref()) {
                        (Data::Hash(values), Some(key)) => {
                            (key.to_owned(), values.get(key).cloned().unwrap_or_default())
                        }
                        (Data::List(values), Some(index)) => (
                            index.to_owned(),
                            index
                                .parse::<usize>()
                                .ok()
                                .and_then(|i| values.get(i).cloned())
                                .unwrap_or_default(),
                        ),
                        (Data::Set(_), Some(member)) => (String::new(), member.to_owned()),
                        (Data::ZSet(values), Some(member)) => (
                            member.to_owned(),
                            values
                                .iter()
                                .find(|v| v.member == member)
                                .map(|v| v.score.clone())
                                .unwrap_or_default(),
                        ),
                        (Data::ZSet(_), None) => (String::new(), "0".into()),
                        _ => (String::new(), String::new()),
                    };
                    self.show_modal(Modal::CollectionItem(CollectionDraft {
                        locator,
                        field,
                        value: text_editor::Content::with_text(&value),
                    }));
                }
            }
            Message::ItemField(value) => {
                if let Some(Modal::CollectionItem(draft)) = &mut self.modal {
                    draft.field = value;
                }
            }
            Message::ItemValue(action) => {
                if let Some(Modal::CollectionItem(draft)) = &mut self.modal {
                    draft.value.perform(action);
                }
            }
            Message::ApplyItem => {
                if !self.can_edit() {
                    return Task::none();
                }
                if let (Some(Modal::CollectionItem(draft)), Some(tab)) = (&self.modal, self.tab()) {
                    let result = (|| {
                        let mut data = tab.draft_data()?;
                        data.edit_item(
                            draft.locator.as_deref(),
                            &draft.field,
                            &draft.value.text(),
                        )?;
                        let value = data.editor_text();
                        if value.len() > MAX_VALUE_BYTES {
                            return Err("편집 가능한 문서 크기를 초과했습니다.".into());
                        }
                        Ok(value)
                    })();
                    match result {
                        Ok(value) => {
                            if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                                tab.replace_text(&value);
                                tab.data_page = 0;
                            }
                            self.modal = None;
                            self.notify(
                                "편집 내용에 반영했습니다. 저장 버튼으로 서버에 적용하세요.",
                                false,
                            );
                        }
                        Err(error) => self.modal_error = Some(error),
                    }
                }
            }
            Message::RemoveItem(locator) => {
                if !self.can_edit() {
                    return Task::none();
                }
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let result = (|| {
                        let mut data = tab.draft_data()?;
                        data.remove_item(&locator)?;
                        Ok::<_, String>(data.editor_text())
                    })();
                    match result {
                        Ok(value) => {
                            tab.replace_text(&value);
                            tab.data_page = 0;
                            self.notify("항목 제거를 편집 내용에 반영했습니다. 저장 전에는 서버 값이 유지됩니다.",false);
                        }
                        Err(error) => self.notify(error, true),
                    }
                }
            }
            Message::FormatJson => {
                if self.can_edit()
                    && let Some(tab) = self.tabs.get_mut(self.active_tab)
                {
                    match serde_json::from_str::<serde_json::Value>(&tab.content.text()) {
                        Ok(value) => tab.replace_text(
                            &serde_json::to_string_pretty(&value).unwrap_or_default(),
                        ),
                        Err(error) => self.notify(format!("JSON 형식을 확인하세요: {error}"), true),
                    }
                }
            }
            Message::Revert => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let baseline = tab.baseline.clone();
                    tab.replace_text(&baseline);
                }
            }
            Message::RequestSave => {
                if self.modal.is_some() || !self.writable() {
                    return Task::none();
                }
                if let Some(tab) = self.tab()
                    && tab.dirty()
                    && tab.snapshot.editable()
                {
                    match tab.draft_data() {
                        Ok(_) => self.show_modal(Modal::ConfirmSave),
                        Err(e) => self.notify(e, true),
                    }
                }
            }
            Message::Save => {
                if !self.writable() {
                    return Task::none();
                }
                if let Some(tab) = self.tab() {
                    match tab.draft_data() {
                        Ok(data) => {
                            let original = tab.snapshot.clone();
                            let backend = self.backend.clone();
                            return self
                                .write_task(async move { backend.save(original, data).await });
                        }
                        Err(error) => self.error(error),
                    }
                }
            }
            Message::Written(result) => {
                self.working = false;
                match result {
                    Ok(snapshot) => {
                        let summary = KeySummary {
                            key: snapshot.key.clone(),
                            kind: snapshot.data.kind(),
                            ttl_ms: snapshot.ttl_now(),
                        };
                        if let Some(key) = self.keys.iter_mut().find(|k| k.key == summary.key) {
                            *key = summary;
                        } else {
                            self.keys.push(summary);
                            self.keys.sort_by(|a, b| a.key.cmp(&b.key));
                        }
                        if let Some(index) = self
                            .tabs
                            .iter()
                            .position(|t| t.snapshot.key == snapshot.key)
                        {
                            self.tabs[index] = EditorTab::new(snapshot);
                            self.active_tab = index;
                        } else {
                            if self.tabs.len() >= 8
                                && let Some(index) = self.tabs.iter().position(|t| !t.dirty())
                            {
                                self.tabs.remove(index);
                            }
                            self.tabs.push(EditorTab::new(snapshot));
                            self.active_tab = self.tabs.len() - 1;
                        }
                        self.notify("서버에 반영했습니다.", false);
                    }
                    Err(error) => self.notify(error, true),
                }
            }
            Message::CopyKey => {
                if let Some(tab) = self.tab() {
                    return iced::clipboard::write(tab.snapshot.key.clone());
                }
            }
            Message::CopyValue => {
                if let Some(tab) = self.tab() {
                    return iced::clipboard::write(tab.content.text());
                }
            }
            Message::ToggleFavorite => {
                if let Some(tab) = self.tab() {
                    let key = tab.snapshot.key.clone();
                    let mut favorites = self.favorites();
                    if favorites.contains(&key) {
                        favorites.retain(|k| k != &key);
                    } else {
                        favorites.push(key);
                    }
                    let mut settings = self.settings.clone();
                    settings.favorites.insert(self.scope(), favorites);
                    self.persist_favorites(settings);
                }
            }
            Message::RemoveFavorite(scope, key) => {
                let mut settings = self.settings.clone();
                settings.remove_favorite(&scope, &key);
                self.persist_favorites(settings);
            }
            Message::ClearFavorites(scope) => {
                let mut settings = self.settings.clone();
                settings.clear_favorites(&scope);
                self.persist_favorites(settings);
            }
            Message::RemoveRecent(key) => {
                self.recent.retain(|value| value != &key);
                self.recent_epoch += 1;
            }
            Message::ClearRecent => {
                self.recent.clear();
                self.recent_epoch += 1;
            }
            Message::OpenConnection(profile) => {
                if self.working || self.connecting {
                    return Task::none();
                }
                let password = profile
                    .as_ref()
                    .filter(|p| p.remember_password)
                    .and_then(|p| storage::read_password(&p.id).ok())
                    .unwrap_or_default();
                self.show_connection(profile, password);
            }
            Message::ConnectionInput(field, value) => {
                if !self.connecting
                    && let Some(Modal::Connection(draft)) = &mut self.modal
                {
                    *match field {
                        ConnectionField::Name => &mut draft.name,
                        ConnectionField::Host => &mut draft.host,
                        ConnectionField::Port => &mut draft.port,
                        ConnectionField::Username => &mut draft.username,
                        ConnectionField::Password => &mut draft.password,
                        ConnectionField::Db => &mut draft.db,
                    } = value;
                }
            }
            Message::Remember(value) => {
                if let Some(Modal::Connection(draft)) = &mut self.modal {
                    draft.remember = value;
                }
            }
            Message::RequestDeleteConnection(id) => {
                if self.working || self.connecting || self.console_working {
                    return Task::none();
                }
                if let Some(profile) = self.settings.profiles.iter().find(|p| p.id == id).cloned() {
                    self.show_modal(Modal::DeleteConnection(profile));
                }
            }
            Message::DeleteConnection => {
                if self.working || self.connecting || self.console_working {
                    return Task::none();
                }
                let Some(Modal::DeleteConnection(profile)) = &self.modal else {
                    return Task::none();
                };
                let id = profile.id.clone();
                let mut settings = self.settings.clone();
                settings.remove_profile(&id);
                if let Err(error) = settings.save() {
                    self.modal_error = Some(error);
                    return Task::none();
                }
                self.settings = settings;
                let password_result = storage::store_password(&id, "", false);
                let active = self.profile.as_ref().is_some_and(|p| p.id == id);
                self.modal = None;
                self.modal_error = None;
                match password_result {
                    Ok(()) => self.notify(
                        "저장된 연결을 삭제했습니다. Redis 데이터는 변경하지 않았습니다.",
                        false,
                    ),
                    Err(error) => self.notify(
                        format!("연결은 삭제했지만 저장된 비밀번호 정리에 실패했습니다: {error}"),
                        true,
                    ),
                }
                if active {
                    self.connect_id += 1;
                    return self.navigation(Navigation::Disconnect, true);
                }
            }
            Message::SaveConnection => {
                if self.working || self.connecting {
                    return Task::none();
                }
                if let Some(Modal::Connection(draft)) = &self.modal {
                    let draft = draft.clone();
                    match draft
                        .profile()
                        .and_then(|profile| self.persist_profile(profile, Some(&draft.password)))
                    {
                        Ok(()) => {
                            self.modal = None;
                            self.modal_error = None;
                            self.notify(
                                "연결을 목록에 저장했습니다. 현재 접속은 변경하지 않았습니다.",
                                false,
                            );
                        }
                        Err(error) => self.modal_error = Some(error),
                    }
                }
            }
            Message::SubmitConnection(test_only) => {
                if self.connecting || self.working {
                    return Task::none();
                }
                if !test_only && self.tabs.iter().any(EditorTab::dirty) {
                    self.modal_error =
                        Some("수정 중인 탭을 저장하거나 닫은 뒤 서버를 전환하세요.".into());
                    return Task::none();
                }
                if let Some(Modal::Connection(draft)) = &self.modal {
                    match draft.profile() {
                        Ok(profile) => {
                            return self.connect(profile, draft.password.clone(), test_only);
                        }
                        Err(error) => self.modal_error = Some(error),
                    }
                }
            }
            Message::Connected(id, profile, test_only, result) => {
                if id != self.connect_id {
                    return Task::none();
                }
                self.connecting = false;
                match result {
                    Ok(backend) => {
                        if test_only {
                            self.modal_error =
                                Some("연결 테스트 성공 · 인증과 DB 접근을 확인했습니다.".into());
                            return Task::none();
                        }
                        let password = if let Some(Modal::Connection(draft)) = &self.modal {
                            Some(draft.password.clone())
                        } else {
                            None
                        };
                        if let Err(error) =
                            self.persist_profile(profile.clone(), password.as_deref())
                        {
                            self.error(error);
                            return Task::none();
                        }
                        let same_server = self.profile.as_ref().is_some_and(|previous| {
                            previous.id == profile.id
                                && previous.host == profile.host
                                && previous.port == profile.port
                                && previous.username == profile.username
                        });
                        if !same_server {
                            self.databases = DatabaseCatalog::default();
                        }
                        self.read_only = true;
                        self.db = profile.db;
                        self.db_jump = self.db.to_string();
                        self.backend = backend;
                        self.profile = Some(profile);
                        self.reset_workspace();
                        self.modal = None;
                        self.modal_error = None;
                        self.query = "*".into();
                        let search = self.search(true);
                        let databases = self.refresh_databases();
                        return Task::batch([search, databases]);
                    }
                    Err(error) => self.error(error),
                }
            }
            Message::ConnectSaved(profile) => {
                return self.navigation(Navigation::Connect(profile), false);
            }
            Message::Db(db) => {
                self.db_jump = db.to_string();
                if db != self.db {
                    return self.navigation(Navigation::Db(db), false);
                }
            }
            Message::DbJumpInput(value) => self.db_jump = value,
            Message::GoDb => match self.db_jump.trim().parse::<u32>() {
                Ok(db) => return self.update(Message::Db(db)),
                Err(_) => self.notify("DB 번호는 0 이상의 정수로 입력하세요.", true),
            },
            Message::RefreshDatabases => return self.refresh_databases(),
            Message::DatabasesLoaded(connection_id, id, result) => {
                if connection_id != self.connect_id || id != self.databases_id {
                    return Task::none();
                }
                self.databases_loading = false;
                match result {
                    Ok(databases) => self.databases = databases,
                    Err(error) => {
                        self.databases.notice = Some(format!("DB 목록 갱신 실패: {error}"))
                    }
                }
            }
            Message::OpenNewKey => {
                if self.modal.is_some() || !self.writable() {
                    return Task::none();
                }
                self.show_modal(Modal::NewKey(NewKeyDraft {
                    key: String::new(),
                    kind: Kind::String,
                    ttl: String::new(),
                    content: text_editor::Content::with_text(Kind::String.template()),
                }));
            }
            Message::NewKeyName(value) => {
                if let Some(Modal::NewKey(draft)) = &mut self.modal {
                    draft.key = value;
                }
            }
            Message::NewKeyKind(kind) => {
                if let Some(Modal::NewKey(draft)) = &mut self.modal {
                    draft.kind = kind;
                    draft.content = text_editor::Content::with_text(kind.template());
                }
            }
            Message::NewKeyTtl(value) => {
                if let Some(Modal::NewKey(draft)) = &mut self.modal {
                    draft.ttl = value;
                }
            }
            Message::NewKeyEditor(action) => {
                if let Some(Modal::NewKey(draft)) = &mut self.modal {
                    draft.content.perform(action);
                }
            }
            Message::CreateKey => {
                if !self.writable() {
                    return Task::none();
                }
                if let Some(Modal::NewKey(draft)) = &self.modal {
                    let result = (|| {
                        if draft.key.is_empty() {
                            return Err("키 이름을 입력하세요.".to_owned());
                        }
                        let ttl = parse_ttl(&draft.ttl)?;
                        let data = if draft.kind == Kind::Stream {
                            let fields: BTreeMap<String, String> =
                                serde_json::from_str(&draft.content.text()).map_err(|e| {
                                    format!("필드와 값은 문자열 JSON 객체로 입력하세요: {e}")
                                })?;
                            if fields.is_empty() {
                                return Err("한 개 이상의 필드를 입력하세요.".into());
                            }
                            Data::Stream(vec![StreamEntry {
                                id: "*".into(),
                                fields: fields.into_iter().collect(),
                            }])
                        } else {
                            Data::parse(draft.kind, &draft.content.text())?
                        };
                        Ok((draft.key.clone(), data, ttl))
                    })();
                    match result {
                        Ok((key, data, ttl)) => {
                            let backend = self.backend.clone();
                            return self
                                .write_task(async move { backend.create(key, data, ttl).await });
                        }
                        Err(error) => self.modal_error = Some(error),
                    }
                }
            }
            Message::OpenTtl => {
                if self.writable() && self.tab().is_some() {
                    self.show_modal(Modal::Ttl(String::new()));
                }
            }
            Message::TtlInput(value) => {
                if let Some(Modal::Ttl(input)) = &mut self.modal {
                    *input = value;
                }
            }
            Message::ApplyTtl => {
                if !self.writable() {
                    return Task::none();
                }
                if self.tab().is_some_and(EditorTab::dirty) {
                    self.modal_error =
                        Some("값 변경을 저장하거나 되돌린 뒤 TTL을 변경하세요.".into());
                    return Task::none();
                }
                if let (Some(Modal::Ttl(input)), Some(tab)) = (&self.modal, self.tab()) {
                    match parse_ttl(input) {
                        Ok(ttl) => {
                            let backend = self.backend.clone();
                            let key = tab.snapshot.key.clone();
                            return self.write_task(async move { backend.set_ttl(key, ttl).await });
                        }
                        Err(error) => self.modal_error = Some(error),
                    }
                }
            }
            Message::RequestDelete => {
                if self.writable() && self.tab().is_some() {
                    self.show_modal(Modal::DeleteKey);
                }
            }
            Message::Delete => {
                if self.writable()
                    && let Some(tab) = self.tab()
                {
                    let snapshot = tab.snapshot.clone();
                    let key = snapshot.key.clone();
                    let backend = self.backend.clone();
                    self.working = true;
                    self.modal = None;
                    return Task::perform(
                        async move { backend.delete(snapshot).await },
                        move |r| Message::Deleted(key.clone(), r),
                    );
                }
            }
            Message::Deleted(key, result) => {
                self.working = false;
                match result {
                    Ok(()) => {
                        self.keys.retain(|k| k.key != key);
                        self.tabs.retain(|t| t.snapshot.key != key);
                        self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
                        self.notify("키를 삭제했습니다.", false);
                    }
                    Err(error) => self.notify(error, true),
                }
            }
            Message::ModalClose => {
                if !self.connecting && !self.working {
                    self.modal = None;
                    self.modal_error = None;
                }
            }
            Message::ConfirmDiscard => {
                if let Some(Modal::Discard(action)) = self.modal.take() {
                    return self.navigation(action, true);
                }
            }
            Message::Reload => {
                let reload = self.navigation(Navigation::Reload, false);
                let databases = self.refresh_databases();
                return Task::batch([reload, databases]);
            }
            Message::PaneResized(event) => self
                .panes
                .resize(event.split, event.ratio.clamp(0.12, 0.88)),
            Message::ToggleConsole => self.console_open = !self.console_open,
            Message::ConsoleInput(input) => self.console_input = input,
            Message::RunConsole => {
                if !self.backend.is_connected() {
                    self.notify("먼저 Redis 연결을 선택하세요.", true);
                    return Task::none();
                }
                if self.console_working || self.working {
                    return Task::none();
                }
                let backend = self.backend.clone();
                let input = self.console_input.clone();
                let read_only = self.read_only;
                self.console_working = true;
                self.console_output = "실행 중…".into();
                return Task::perform(
                    async move { backend.console(input, read_only).await },
                    Message::ConsoleResult,
                );
            }
            Message::ConsoleResult(result) => {
                self.console_working = false;
                self.console_output = match result {
                    Ok(output) => output,
                    Err(error) => format!("오류: {error}"),
                };
            }
            Message::ValueFind(value) => {
                self.find = value;
                self.find_offset = 0;
                self.find_message.clear();
            }
            Message::FindNext => {
                let needle = self.find.clone();
                let offset = self.find_offset;
                if !needle.is_empty()
                    && let Some(tab) = self.tabs.get_mut(self.active_tab)
                {
                    let text = tab.content.text();
                    let start = text.floor_char_boundary(offset.min(text.len()));
                    let found = text[start..]
                        .find(&needle)
                        .map(|p| p + start)
                        .or_else(|| text[..start].find(&needle));
                    if let Some(index) = found {
                        let before = &text[..index];
                        let line = before.bytes().filter(|c| *c == b'\n').count();
                        let column = before.rsplit('\n').next().unwrap_or("").len();
                        tab.content.move_to(iced::advanced::text::editor::Cursor {
                            position: iced::advanced::text::editor::Position { line, column },
                            selection: None,
                        });
                        for _ in needle.chars() {
                            tab.content
                                .perform(text_editor::Action::Select(text_editor::Motion::Right));
                        }
                        if tab.mode == ViewMode::Table || tab.mode == ViewMode::Diff {
                            tab.mode = ViewMode::Json;
                        }
                        self.find_offset = index + needle.len();
                        self.find_message =
                            format!("{}행 · {}개 일치", line + 1, text.matches(&needle).count());
                    } else {
                        self.find_message = "일치하는 내용 없음".into();
                    }
                }
            }
            Message::FocusQuery => return iced::widget::operation::focus("key-search"),
            Message::FocusValueFind => return iced::widget::operation::focus("value-search"),
            Message::StreamAdd => {
                if self.writable() {
                    self.show_modal(Modal::StreamAdd(text_editor::Content::with_text(
                        Kind::Stream.template(),
                    )));
                }
            }
            Message::StreamEditor(action) => {
                if let Some(Modal::StreamAdd(content)) = &mut self.modal {
                    content.perform(action);
                }
            }
            Message::SubmitStreamEntry => {
                if !self.writable() {
                    return Task::none();
                }
                if let (Some(Modal::StreamAdd(content)), Some(tab)) = (&self.modal, self.tab()) {
                    match serde_json::from_str::<BTreeMap<String, String>>(&content.text()) {
                        Ok(fields) if !fields.is_empty() => {
                            let backend = self.backend.clone();
                            let key = tab.snapshot.key.clone();
                            return self
                                .write_task(async move { backend.stream_add(key, fields).await });
                        }
                        _ => {
                            self.modal_error =
                                Some("한 개 이상의 필드·문자열 값을 JSON 객체로 입력하세요.".into())
                        }
                    }
                }
            }
            Message::StreamDelete(id) => {
                if self.writable() {
                    self.show_modal(Modal::StreamDelete(id));
                }
            }
            Message::ConfirmStreamDelete => {
                if self.writable()
                    && let (Some(Modal::StreamDelete(id)), Some(tab)) = (&self.modal, self.tab())
                {
                    let backend = self.backend.clone();
                    let key = tab.snapshot.key.clone();
                    let id = id.clone();
                    return self.write_task(async move { backend.stream_delete(key, id).await });
                }
            }
            Message::Help => self.show_modal(Modal::Help),
            Message::Quit => return self.navigation(Navigation::Quit, false),
        }
        Task::none()
    }
}

fn parse_ttl(input: &str) -> Result<Option<u64>, String> {
    if input.trim().is_empty() {
        return Ok(None);
    }
    let seconds = input
        .trim()
        .parse::<u64>()
        .map_err(|_| "TTL은 초 단위의 양의 정수로 입력하세요.".to_owned())?;
    if seconds == 0 || seconds > 315_576_000 {
        return Err("TTL은 1초~10년 사이로 입력하세요. 만료를 해제하려면 비워두세요.".into());
    }
    Ok(Some(seconds))
}
