use crate::{
    app::*,
    model::*,
    style::{self, Button, Icon},
};
use iced::{
    Alignment, Border, Color, Element, Fill, Font, Length,
    widget::{
        self, button, checkbox, column, container, opaque, pane_grid, pick_list, responsive, row,
        rule, scrollable, space, stack, text, text_editor, text_input, tooltip,
    },
};

fn muted<'a>(value: impl Into<String>) -> widget::Text<'a> {
    text(value.into()).size(12).color(style::MUTED)
}
fn strong<'a>(value: impl Into<String>, size: f32) -> widget::Text<'a> {
    text(value.into()).size(size).font(Font {
        weight: iced::font::Weight::Semibold,
        ..style::UI_FONT
    })
}
fn line<'a>() -> Element<'a, Message> {
    rule::horizontal(1).into()
}
fn icon_button<'a>(
    icon: Icon,
    label: &'static str,
    message: Option<Message>,
) -> Element<'a, Message> {
    tooltip(
        button(style::icon(icon, style::MUTED, 18.0))
            .padding(8)
            .on_press_maybe(message)
            .style(|_, status| style::button(Button::Ghost, status)),
        text(label).size(12),
        tooltip::Position::Bottom,
    )
    .into()
}
fn action<'a>(
    label: &'static str,
    icon: Icon,
    message: Option<Message>,
    kind: Button,
) -> Element<'a, Message> {
    let color = if matches!(kind, Button::Primary) {
        Color::from_rgb8(14, 42, 33)
    } else if matches!(kind, Button::Danger) {
        style::DANGER
    } else {
        style::TEXT
    };
    button(
        row![style::icon(icon, color, 17.0), text(label).size(13)]
            .spacing(8)
            .align_y(Alignment::Center),
    )
    .padding([10, 16])
    .on_press_maybe(message)
    .style(move |_, status| style::button(kind, status))
    .into()
}
fn badge<'a>(kind: Kind) -> Element<'a, Message> {
    let color = style::badge(kind);
    container(text(kind.label()).size(11).color(color))
        .padding([3, 7])
        .style(move |_| container::Style {
            background: Some(color.scale_alpha(0.07).into()),
            border: Border {
                color: color.scale_alpha(0.35),
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .into()
}
fn clip(value: &str, max: usize) -> String {
    let mut chars = value.chars();
    let mut out: String = chars.by_ref().take(max).collect();
    if chars.next().is_some() {
        out.push('…');
    }
    out
}

pub fn view(app: &App) -> Element<'_, Message> {
    let panes = pane_grid(&app.panes, |_, pane, _| {
        pane_grid::Content::new(match pane {
            Pane::Connections => connections(app),
            Pane::Keys => keys(app),
            Pane::Editor => editor(app),
        })
    })
    .spacing(1)
    .min_size(180)
    .on_resize(6, Message::PaneResized);
    let mut content = column![toolbar(app), line(), panes]
        .width(Fill)
        .height(Fill);
    if let Some((notice, error, _)) = &app.notice {
        let color = if *error { style::DANGER } else { style::ACCENT };
        content = content.push(
            container(
                row![
                    text(notice).size(12).color(color),
                    space::horizontal(),
                    icon_button(Icon::Close, "알림 닫기", Some(Message::DismissNotice))
                ]
                .align_y(Alignment::Center)
                .spacing(10),
            )
            .padding([4, 16])
            .style(style::surface),
        );
    }
    content = content
        .push(line())
        .push(console(app))
        .push(line())
        .push(status(app));
    let base: Element<'_, Message> = container(content)
        .width(Fill)
        .height(Fill)
        .style(|_| container::Style {
            background: Some(style::BG.into()),
            text_color: Some(style::TEXT),
            ..Default::default()
        })
        .into();
    if let Some(modal) = &app.modal {
        let overlay = opaque(responsive(move |size| {
            container(modal_view(app, modal, size))
                .center_x(Fill)
                .center_y(Fill)
                .padding(16)
                .style(|_| container::Style {
                    background: Some(Color::from_rgba(0.0, 0.0, 0.0, 0.65).into()),
                    ..Default::default()
                })
                .into()
        }));
        stack![base, overlay].into()
    } else {
        base
    }
}

fn toolbar(app: &App) -> Element<'_, Message> {
    let state = if !app.backend.is_connected() {
        "연결 안 됨"
    } else {
        "연결됨"
    };
    let color = if !app.backend.is_connected() {
        style::MUTED
    } else {
        style::ACCENT
    };
    container(
        row![
            widget::svg(widget::svg::Handle::from_memory(
                include_bytes!("../assets/redis-manager.svg").as_slice(),
            ))
            .width(27)
            .height(27),
            strong("Redis Manager", 16.0),
            text("/ ").color(style::LINE),
            strong(app.name(), 14.0),
            text(if app.profile.is_some() {
                format!("/ {}", app.databases.choice(app.db))
            } else {
                String::new()
            })
            .size(14)
            .color(style::MUTED),
            tooltip(
                text(
                    app.profile
                        .as_ref()
                        .map(|profile| format!("({})", clip(&profile.host, 26)))
                        .unwrap_or_default()
                )
                .font(style::UI_FONT)
                .size(11)
                .color(style::MUTED),
                text(
                    app.profile
                        .as_ref()
                        .map(|profile| format!("연결 호스트: {}", profile.host))
                        .unwrap_or_default()
                )
                .size(12),
                tooltip::Position::Bottom,
            ),
            space::horizontal(),
            text("●").size(11).color(color),
            text(state).size(12).color(style::MUTED),
            container(space::horizontal().width(1))
                .height(20)
                .style(|_| container::Style {
                    background: Some(style::LINE.into()),
                    ..Default::default()
                }),
            text("조회 전용").size(12).color(style::ACCENT),
            icon_button(Icon::Settings, "도움말 · 단축키", Some(Message::Help))
        ]
        .spacing(14)
        .align_y(Alignment::Center),
    )
    .padding([10, 18])
    .style(style::panel)
    .into()
}

fn connections(app: &App) -> Element<'_, Message> {
    let mut servers = column![
        row![
            strong("연결", 14.0),
            space::horizontal(),
            icon_button(
                Icon::Plus,
                "연결 추가",
                (!app.working).then_some(Message::OpenConnection(None))
            )
        ]
        .align_y(Alignment::Center)
    ]
    .spacing(8);
    for profile in &app.settings.profiles {
        let selected = app.profile.as_ref().is_some_and(|p| p.id == profile.id);
        let profile_row = row![
            button(
                row![
                    style::icon(
                        Icon::Database,
                        if selected {
                            style::ACCENT
                        } else {
                            style::MUTED
                        },
                        18.0
                    ),
                    text(clip(&profile.name, 18)).size(13)
                ]
                .spacing(9)
                .align_y(Alignment::Center)
            )
            .width(Fill)
            .padding([10, 8])
            .on_press_maybe((!app.working).then(|| Message::ConnectSaved(profile.clone())))
            .style(move |_, status| style::button(
                if selected {
                    Button::Selected
                } else {
                    Button::Ghost
                },
                status
            )),
            icon_button(
                Icon::Edit,
                "연결 설정",
                Some(Message::OpenConnection(Some(profile.clone())))
            ),
            icon_button(
                Icon::Trash,
                "저장된 연결 삭제",
                (!app.connecting && !app.working && !app.console_working)
                    .then(|| Message::RequestDeleteConnection(profile.id.clone()))
            ),
        ]
        .spacing(2)
        .align_y(Alignment::Center);
        servers = servers.push(profile_row);
    }
    if app.profile.is_some() {
        let databases = app.databases.choices(app.db);
        servers = servers.push(
            container(
                column![
                    row![
                        pick_list(
                            databases,
                            Some(app.databases.choice(app.db)),
                            |choice: crate::database::DatabaseChoice| Message::Db(choice.index)
                        )
                        .text_size(12)
                        .padding([7, 10])
                        .width(Fill),
                        icon_button(
                            Icon::Refresh,
                            "DB 목록과 전체 키 개수 새로고침",
                            (!app.connecting && !app.databases_loading)
                                .then_some(Message::RefreshDatabases)
                        )
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                    row![
                        text_input("DB 번호 직접 입력", &app.db_jump)
                            .id("db-jump")
                            .on_input(Message::DbJumpInput)
                            .on_submit(Message::GoDb)
                            .padding([7, 9])
                            .size(12)
                            .style(style::input)
                            .width(Fill),
                        icon_button(
                            Icon::Play,
                            "입력한 DB 번호로 이동",
                            (!app.connecting && !app.working).then_some(Message::GoDb)
                        )
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center),
                    muted(if app.databases_loading {
                        "DB 목록 조회 중…".into()
                    } else if let Some(count) = app.databases.total_databases {
                        format!("{count}개 DB · 괄호는 전체 키 수")
                    } else {
                        "DB 번호로 직접 이동할 수 있습니다".into()
                    }),
                ]
                .spacing(6),
            )
            .padding([4, 4]),
        );
        if let Some(notice) = &app.databases.notice {
            servers = servers.push(text(notice).size(11).color(style::AMBER));
        }
    }
    if app.settings.profiles.is_empty() {
        servers =
            servers.push(container(muted("연결을 추가해 실제 서버에 접속하세요.")).padding([8, 6]));
    }
    let mut saved = column![
        row![
            style::icon(Icon::Star, style::MUTED, 17.0),
            strong("즐겨찾기", 13.0),
            space::horizontal(),
            icon_button(
                Icon::Trash,
                "현재 DB의 즐겨찾기 기록 모두 지우기",
                (!app.favorites().is_empty()).then(|| Message::ClearFavorites(app.scope()))
            )
        ]
        .spacing(10)
        .align_y(Alignment::Center)
    ]
    .spacing(6);
    for key in app.favorites().into_iter().take(10) {
        saved = saved.push(
            row![
                button(
                    row![
                        style::icon(Icon::Key, style::MUTED, 16.0),
                        text(clip(&key, 23)).size(12)
                    ]
                    .spacing(10),
                )
                .width(Fill)
                .padding([8, 10])
                .on_press(Message::OpenKey(key.clone()))
                .style(|_, s| style::button(Button::Ghost, s)),
                icon_button(
                    Icon::Close,
                    "즐겨찾기 기록에서 제거",
                    Some(Message::RemoveFavorite(app.scope(), key))
                )
            ]
            .align_y(Alignment::Center),
        );
    }
    let mut recent = column![
        row![
            style::icon(Icon::Clock, style::MUTED, 17.0),
            strong("최근 키", 13.0),
            space::horizontal(),
            icon_button(
                Icon::Trash,
                "최근 키 기록 모두 지우기",
                (!app.recent.is_empty()).then_some(Message::ClearRecent)
            )
        ]
        .spacing(10)
        .align_y(Alignment::Center)
    ]
    .spacing(6);
    for key in &app.recent {
        recent = recent.push(
            row![
                button(
                    row![
                        style::icon(Icon::Key, style::MUTED, 16.0),
                        text(clip(key, 23)).size(12)
                    ]
                    .spacing(10),
                )
                .width(Fill)
                .padding([8, 10])
                .on_press(Message::OpenKey(key.clone()))
                .style(|_, s| style::button(Button::Ghost, s)),
                icon_button(
                    Icon::Close,
                    "최근 키 기록에서 제거",
                    Some(Message::RemoveRecent(key.clone()))
                )
            ]
            .align_y(Alignment::Center),
        );
    }
    let body = column![servers, line(), saved, line(), recent].spacing(20);
    container(scrollable(body).height(Fill))
        .padding([14, 14])
        .width(Fill)
        .height(Fill)
        .style(style::panel)
        .into()
}

fn keys(app: &App) -> Element<'_, Message> {
    if !app.backend.is_connected() {
        return container(
            column![
                style::icon(Icon::Search, style::MUTED, 28.0),
                strong("연결을 선택하세요", 15.0),
                muted("접속 후 키를 검색할 수 있습니다.")
            ]
            .spacing(14)
            .align_x(Alignment::Center),
        )
        .center_x(Fill)
        .center_y(Fill)
        .padding(16)
        .style(style::panel)
        .into();
    }
    let search = row![
        style::icon(Icon::Search, style::MUTED, 19.0),
        text_input("키 패턴 검색 · user:*", &app.query)
            .id("key-search")
            .on_input(Message::Query)
            .on_submit(Message::Search)
            .padding([11, 8])
            .size(14)
            .style(style::input),
        icon_button(Icon::Play, "검색 실행 · Enter", Some(Message::Search))
    ]
    .spacing(7)
    .align_y(Alignment::Center);
    let filter = row![
        pick_list(Filter::ALL, Some(app.filter), Message::Filter)
            .width(Fill)
            .padding([9, 12])
            .text_size(12),
        icon_button(Icon::Refresh, "키 목록 새로고침", Some(Message::Search))
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let caption = if app.scanning {
        format!("검색 중… · {}개 불러옴", app.keys.len())
    } else if app.scan_complete {
        format!("검색 완료 · {}개", app.keys.len())
    } else {
        format!("{}개 불러옴 · 검색 진행 가능", app.keys.len())
    };
    let mut items = column![].spacing(3);
    for key in app
        .keys
        .iter()
        .skip(app.key_page * PAGE_SIZE)
        .take(PAGE_SIZE)
    {
        let active = app.tab().is_some_and(|t| t.snapshot.key == key.key);
        let loading = app.loading_key.as_ref() == Some(&key.key);
        let content = column![
            row![
                text(clip(&key.key, 38)).size(14),
                space::horizontal(),
                badge(key.kind)
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            muted(if loading {
                "불러오는 중…".into()
            } else {
                format!("TTL {}", format_ttl(key.ttl_ms))
            })
        ]
        .spacing(6);
        items = items.push(
            button(content)
                .width(Fill)
                .padding([12, 12])
                .on_press_maybe((!app.working).then(|| Message::OpenKey(key.key.clone())))
                .style(move |_, s| {
                    style::button(
                        if active {
                            Button::Selected
                        } else {
                            Button::Ghost
                        },
                        s,
                    )
                }),
        );
    }
    if app.keys.is_empty() {
        items = items.push(
            container(
                column![
                    style::icon(Icon::Search, style::MUTED, 28.0),
                    text(if app.scanning {
                        "키를 찾고 있습니다"
                    } else if app.scan_complete {
                        "일치하는 키가 없습니다"
                    } else {
                        "계속 검색해보세요"
                    })
                    .size(13)
                    .color(style::MUTED),
                    muted("키 이름에 Redis 패턴을 사용할 수 있어요.")
                ]
                .spacing(14)
                .align_x(Alignment::Center),
            )
            .center_x(Fill)
            .padding([40, 10]),
        );
    }
    let mut lower = column![].spacing(8);
    if app.keys.len() > PAGE_SIZE {
        lower = lower.push(
            row![
                icon_button(
                    Icon::ChevronLeft,
                    "이전 페이지",
                    (app.key_page > 0).then_some(Message::Page(-1))
                ),
                space::horizontal(),
                muted(format!(
                    "{} / {}",
                    app.key_page + 1,
                    app.keys.len().div_ceil(PAGE_SIZE)
                )),
                space::horizontal(),
                icon_button(
                    Icon::ChevronRight,
                    "다음 페이지",
                    ((app.key_page + 1) * PAGE_SIZE < app.keys.len()).then_some(Message::Page(1))
                )
            ]
            .align_y(Alignment::Center),
        );
    }
    if app.scanning {
        lower = lower.push(action(
            "검색 중단",
            Icon::Close,
            Some(Message::CancelSearch),
            Button::Secondary,
        ));
    } else if !app.scan_complete && app.keys.len() < MAX_KEYS {
        lower = lower.push(action(
            "더 검색하기",
            Icon::Search,
            Some(Message::MoreKeys),
            Button::Secondary,
        ));
    }
    let new_key = button(
        row![
            space::horizontal(),
            style::icon(Icon::Plus, style::TEXT, 17.0),
            text("새 키").size(13),
            space::horizontal()
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding(11)
    .on_press_maybe((!app.read_only && !app.working).then_some(Message::OpenNewKey))
    .style(|_, s| style::button(Button::Secondary, s));
    container(
        column![
            search,
            filter,
            container(muted(caption)).padding([4, 0]),
            muted("키 이름 ↑ · 문자열 오름차순"),
            scrollable(items).height(Fill),
            lower,
            if app.read_only {
                container(muted("조회 전용 · 데이터를 변경하지 않습니다")).into()
            } else {
                Element::from(new_key)
            }
        ]
        .spacing(12),
    )
    .padding([18, 16])
    .width(Fill)
    .height(Fill)
    .style(style::panel)
    .into()
}

fn editor(app: &App) -> Element<'_, Message> {
    let mut tabs = row![].spacing(5);
    for (index, tab) in app.tabs.iter().enumerate() {
        let active = index == app.active_tab;
        let tab_row = row![
            button(
                row![
                    text(clip(&tab.snapshot.key, 23)).size(12),
                    text(if tab.dirty() { "●" } else { "" })
                        .size(8)
                        .color(style::ACCENT)
                ]
                .spacing(7)
            )
            .padding([11, 10])
            .on_press(Message::ActivateTab(index))
            .style(move |_, s| style::button(Button::Tab(active), s)),
            icon_button(
                Icon::Close,
                "탭 닫기",
                (!app.working).then_some(Message::CloseTab(index))
            )
        ]
        .spacing(0)
        .align_y(Alignment::Center);
        tabs = tabs.push(container(tab_row).style(move |_| container::Style {
            background: active.then_some(style::SURFACE.into()),
            ..Default::default()
        }));
    }
    let tabbar = container(
        scrollable(tabs)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new(),
            ))
            .height(43),
    )
    .padding([4, 8]);
    let Some(tab) = app.tab() else {
        return column![
            tabbar,
            line(),
            container(
                column![
                    style::icon(Icon::Database, style::MUTED, 42.0),
                    strong(
                        if app.loading_key.is_some() {
                            "값을 불러오고 있습니다"
                        } else if !app.backend.is_connected() {
                            "연결을 선택하세요"
                        } else {
                            "키를 선택하세요"
                        },
                        20.0
                    ),
                    muted(if app.backend.is_connected() {
                        "키를 열면 자료형에 맞는 화면에서 값을 조회할 수 있습니다."
                    } else {
                        "왼쪽에서 연결을 추가하거나 저장된 연결을 선택하세요."
                    }),
                ]
                .spacing(20)
                .align_x(Alignment::Center)
            )
            .center_x(Fill)
            .center_y(Fill)
        ]
        .height(Fill)
        .into();
    };
    let favorite = app.favorites().contains(&tab.snapshot.key);
    let mut heading = row![
        strong(clip(&tab.snapshot.key, 64), 22.0),
        badge(tab.snapshot.data.kind()),
        space::horizontal(),
        icon_button(
            Icon::Star,
            if favorite {
                "즐겨찾기 해제"
            } else {
                "즐겨찾기에 추가"
            },
            Some(Message::ToggleFavorite)
        ),
        icon_button(Icon::Copy, "키 이름 복사", Some(Message::CopyKey)),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    if !app.read_only {
        heading = heading.push(icon_button(
            Icon::Trash,
            "키 삭제",
            (!app.read_only && !app.working && !tab.snapshot.limited && !tab.snapshot.binary)
                .then_some(Message::RequestDelete),
        ));
    }
    let meta = container(
        row![
            style::icon(Icon::Clock, style::MUTED, 17.0),
            text(format!("TTL {}", format_ttl(tab.snapshot.ttl_now())))
                .size(13)
                .color(style::MUTED),
            if app.read_only {
                Element::from(space::horizontal().width(0))
            } else {
                Element::from(icon_button(
                    Icon::Edit,
                    "TTL 변경",
                    (!app.read_only && !app.working).then_some(Message::OpenTtl),
                ))
            },
            text("│").color(style::LINE),
            muted(format!(
                "표시 크기 {}",
                format_bytes(tab.content.text().len())
            )),
            space::horizontal(),
            icon_button(
                Icon::Refresh,
                "값 새로고침 · F5",
                (!app.working).then_some(Message::Reload)
            )
        ]
        .spacing(9)
        .align_y(Alignment::Center),
    )
    .padding([2, 10])
    .style(style::card);
    let is_string = matches!(tab.snapshot.data, Data::String(_) | Data::Unsupported(_));
    let views = if is_string {
        vec![(ViewMode::Json, "JSON"), (ViewMode::Raw, "원문")]
    } else {
        vec![(ViewMode::Table, "표"), (ViewMode::Json, "JSON")]
    };
    let mut modes = row![].spacing(6);
    for (mode, label) in views {
        let selected = mode == tab.mode;
        modes = modes.push(
            button(text(label).size(13))
                .padding([9, 14])
                .on_press(Message::Mode(mode))
                .style(move |_, s| style::button(Button::Tab(selected), s)),
        );
    }
    modes = modes.push(space::horizontal());
    if matches!(tab.mode, ViewMode::Json) && !app.read_only {
        modes = modes.push(
            button(text("JSON 정렬").size(11))
                .padding([7, 10])
                .on_press_maybe(app.can_edit().then_some(Message::FormatJson))
                .style(|_, s| style::button(Button::Ghost, s)),
        );
    }
    modes = modes.push(icon_button(Icon::Copy, "값 복사", Some(Message::CopyValue)));
    let content: Element<'_, Message> = match tab.mode {
        ViewMode::Table => table_view(
            tab,
            app.read_only || app.working || tab.snapshot.binary || tab.snapshot.limited,
        ),
        ViewMode::Diff => comparison(tab),
        ViewMode::Json => text_editor(&tab.content)
            .font(style::DATA_FONT)
            .size(style::DATA_TEXT_SIZE)
            .line_height(1.6)
            .height(Fill)
            .padding(18)
            .on_action(Message::Editor)
            .style(style::editor)
            .highlight_with::<iced::highlighter::Highlighter>(
                iced::highlighter::Settings {
                    token: "json".into(),
                    theme: iced::highlighter::Theme::Base16Ocean,
                },
                |highlight, _| iced::advanced::text::highlighter::Format {
                    color: highlight.color(),
                    font: None,
                },
            )
            .into(),
        ViewMode::Raw => text_editor(&tab.content)
            .font(style::DATA_FONT)
            .size(style::DATA_TEXT_SIZE)
            .line_height(1.6)
            .height(Fill)
            .padding(18)
            .on_action(Message::Editor)
            .style(style::editor)
            .into(),
    };
    let search = row![
        style::icon(Icon::Search, style::MUTED, 17.0),
        text_input("값 내 검색 · Ctrl+F", &app.find)
            .id("value-search")
            .on_input(Message::ValueFind)
            .on_submit(Message::FindNext)
            .padding([9, 10])
            .size(12)
            .style(style::input),
        icon_button(
            Icon::ChevronRight,
            "다음 일치 항목 · Enter",
            (!app.find.is_empty()).then_some(Message::FindNext)
        )
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    let mut body = column![heading, meta, modes, line(), content, search].spacing(12);
    if tab.snapshot.limited {
        body = body.push(muted(format!(
            "일부 데이터만 표시합니다 · 전체 {}개/바이트",
            tab.snapshot.total_items
        )));
    }
    if tab.snapshot.binary {
        body = body.push(
            text("바이너리 데이터를 대체 문자로 표시하고 있습니다 · 읽기 전용")
                .size(12)
                .color(style::AMBER),
        );
    }
    if !app.find_message.is_empty() {
        body = body.push(muted(&app.find_message));
    }
    let footer: Element<'_, Message> = if app.read_only {
        row![
            muted("조회 전용"),
            space::horizontal(),
            muted("F5 새로고침 · Ctrl+F 값 검색")
        ]
        .align_y(Alignment::Center)
        .into()
    } else {
        row![
            muted(if app.working {
                "서버에 반영하는 중…"
            } else if matches!(tab.snapshot.data, Data::Stream(_)) {
                "Stream은 항목 추가·삭제로 편집합니다"
            } else if app.read_only {
                "읽기 전용"
            } else {
                "기존 만료 시각 유지"
            }),
            space::horizontal(),
            action(
                "되돌리기",
                Icon::Undo,
                (tab.dirty() && !app.working).then_some(Message::Revert),
                Button::Secondary
            ),
            action(
                "저장  Ctrl+S",
                Icon::Save,
                (tab.dirty() && app.can_edit()).then_some(Message::RequestSave),
                Button::Primary
            )
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .into()
    };
    column![
        tabbar,
        line(),
        container(body).padding([16, 20]).height(Fill),
        line(),
        container(footer).padding([14, 20])
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn table_view<'a>(tab: &EditorTab, read_only: bool) -> Element<'a, Message> {
    let data = if tab.snapshot.editable() {
        tab.draft_data()
            .unwrap_or_else(|_| tab.snapshot.data.clone())
    } else {
        tab.snapshot.data.clone()
    };
    let mut rows: Vec<(String, String, Option<String>)> = Vec::new();
    let (left, right) = match data {
        Data::Hash(values) => {
            for (field, value) in values {
                rows.push((field.clone(), value, Some(field)));
            }
            ("필드", "값")
        }
        Data::List(values) => {
            for (index, value) in values.into_iter().enumerate() {
                rows.push((index.to_string(), value, Some(index.to_string())));
            }
            ("인덱스", "값")
        }
        Data::Set(values) => {
            for (index, value) in values.into_iter().enumerate() {
                rows.push(((index + 1).to_string(), value.clone(), Some(value)));
            }
            ("#", "멤버")
        }
        Data::ZSet(values) => {
            for value in values {
                rows.push((value.score, value.member.clone(), Some(value.member)));
            }
            ("점수", "멤버")
        }
        Data::Stream(entries) => {
            for entry in entries {
                rows.push((
                    entry.id.clone(),
                    serde_json::to_string(&entry.fields).unwrap_or_default(),
                    Some(entry.id),
                ));
            }
            ("항목 ID", "필드 · 값")
        }
        _ => {
            return container(muted("JSON 또는 원문 보기에서 확인하세요."))
                .padding(20)
                .into();
        }
    };
    let total = rows.len();
    let pages = total.div_ceil(PAGE_SIZE).max(1);
    let mut table = column![
        container(
            row![
                strong(left, 12.0).width(Length::FillPortion(1)),
                strong(right, 12.0).width(Length::FillPortion(3))
            ]
            .spacing(16)
        )
        .padding([11, 14])
        .style(style::surface),
        line()
    ]
    .spacing(0);
    // Build only one page of row widgets; the backing data is independently capped.
    for (index, (left, right, id)) in rows
        .into_iter()
        .skip(tab.data_page * PAGE_SIZE)
        .take(PAGE_SIZE)
        .enumerate()
    {
        let mut cells = row![
            text(clip(&left, 80))
                .size(style::DATA_TEXT_SIZE)
                .font(style::DATA_FONT)
                .shaping(text::Shaping::Advanced)
                .line_height(1.5)
                .color(style::TEXT)
                .width(Length::FillPortion(1)),
            text(clip(&right, 180))
                .size(style::DATA_TEXT_SIZE)
                .font(style::DATA_FONT)
                .shaping(text::Shaping::Advanced)
                .line_height(1.5)
                .width(Length::FillPortion(3))
        ]
        .spacing(16)
        .align_y(Alignment::Center);
        if let Some(id) = id.filter(|_| !read_only) {
            if matches!(tab.snapshot.data, Data::Stream(_)) {
                cells = cells.push(icon_button(
                    Icon::Trash,
                    "Stream 항목 삭제",
                    (!read_only).then_some(Message::StreamDelete(id)),
                ));
            } else {
                cells = cells
                    .push(icon_button(
                        Icon::Edit,
                        "항목 편집",
                        (!read_only).then(|| Message::EditItem(Some(id.clone()))),
                    ))
                    .push(icon_button(
                        Icon::Trash,
                        "편집 내용에서 항목 제거",
                        (!read_only).then_some(Message::RemoveItem(id)),
                    ));
            }
        }
        table = table.push(container(cells).padding([12, 14]).style(move |_| {
            container::Style {
                background: Some(
                    if index % 2 == 0 {
                        style::BG
                    } else {
                        style::SURFACE
                    }
                    .into(),
                ),
                ..Default::default()
            }
        }));
    }
    let mut controls = row![muted(format!("{total}개 항목")), space::horizontal()]
        .spacing(8)
        .align_y(Alignment::Center);
    if pages > 1 {
        controls = controls
            .push(icon_button(
                Icon::ChevronLeft,
                "이전 항목",
                (tab.data_page > 0).then_some(Message::DataPage(-1)),
            ))
            .push(muted(format!("{} / {pages}", tab.data_page + 1)))
            .push(icon_button(
                Icon::ChevronRight,
                "다음 항목",
                (tab.data_page + 1 < pages).then_some(Message::DataPage(1)),
            ));
    }
    if !read_only && matches!(tab.snapshot.data, Data::Stream(_)) {
        controls = controls.push(action(
            "항목 추가",
            Icon::Plus,
            (!read_only).then_some(Message::StreamAdd),
            Button::Secondary,
        ));
    } else if !read_only {
        controls = controls.push(action(
            "항목 추가",
            Icon::Plus,
            (!read_only).then_some(Message::EditItem(None)),
            Button::Secondary,
        ));
        controls = controls.push(action(
            "JSON으로 편집",
            Icon::Edit,
            Some(Message::Mode(ViewMode::Json)),
            Button::Secondary,
        ));
    }
    column![
        container(scrollable(table).height(Fill))
            .style(style::card)
            .height(Fill),
        controls
    ]
    .spacing(12)
    .height(Fill)
    .into()
}

fn comparison<'a>(tab: &EditorTab) -> Element<'a, Message> {
    let before = tab
        .baseline
        .lines()
        .take(200)
        .collect::<Vec<_>>()
        .join("\n");
    let after = tab
        .content
        .text()
        .lines()
        .take(200)
        .collect::<Vec<_>>()
        .join("\n");
    let left = column![
        muted("저장된 값"),
        line(),
        text(before)
            .font(Font::MONOSPACE)
            .size(12)
            .color(if tab.dirty() {
                Color::from_rgb8(229, 162, 169)
            } else {
                style::MUTED
            })
    ]
    .spacing(12)
    .width(Length::FillPortion(1));
    let right = column![
        muted("수정한 값"),
        line(),
        text(after)
            .font(Font::MONOSPACE)
            .size(12)
            .color(if tab.dirty() {
                style::ACCENT
            } else {
                style::TEXT
            })
    ]
    .spacing(12)
    .width(Length::FillPortion(1));
    container(scrollable(row![left, rule::vertical(1), right].spacing(18)))
        .padding(16)
        .height(Fill)
        .style(style::card)
        .into()
}

fn console(app: &App) -> Element<'_, Message> {
    let heading = button(
        row![
            style::icon(
                if app.console_open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                style::MUTED,
                16.0
            ),
            text("명령어 콘솔").size(12),
            space::horizontal(),
            muted(if app.console_open {
                "이름·DB는 현재 연결을 사용합니다"
            } else {
                ""
            })
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([10, 18])
    .on_press(Message::ToggleConsole)
    .style(|_, s| style::button(Button::Ghost, s));
    if !app.console_open {
        return container(heading).style(style::surface).into();
    }
    let input = row![
        text_input("PING", &app.console_input)
            .on_input(Message::ConsoleInput)
            .on_submit(Message::RunConsole)
            .padding(10)
            .size(13)
            .font(Font::MONOSPACE)
            .style(style::input),
        action(
            if app.console_working {
                "실행 중"
            } else {
                "실행"
            },
            Icon::Play,
            (app.backend.is_connected() && !app.console_working && !app.working)
                .then_some(Message::RunConsole),
            Button::Secondary
        )
    ]
    .spacing(10);
    container(
        column![
            heading,
            container(
                column![
                    input,
                    scrollable(text(&app.console_output).size(12).font(Font::MONOSPACE))
                        .height(110)
                ]
                .spacing(10)
            )
            .padding([4, 18])
        ]
        .spacing(3),
    )
    .padding(iced::Padding {
        bottom: 10.0,
        ..Default::default()
    })
    .style(style::surface)
    .into()
}

fn status(app: &App) -> Element<'_, Message> {
    container(
        row![
            text("●").size(10).color(if !app.backend.is_connected() {
                style::MUTED
            } else {
                style::ACCENT
            }),
            muted(app.name()),
            text("│").color(style::LINE),
            muted(if app.profile.is_some() {
                app.databases.choice(app.db).to_string()
            } else {
                "미연결".into()
            }),
            text("│").color(style::LINE),
            muted(if app.read_only {
                "읽기 전용"
            } else {
                "읽기 · 쓰기"
            }),
            space::horizontal(),
            muted(if !app.backend.is_connected() {
                "Redis 서버에 연결되지 않음"
            } else if app.working {
                "작업 중…"
            } else {
                ""
            })
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([7, 18])
    .style(style::panel)
    .into()
}

fn form_input<'a>(
    label: &'static str,
    placeholder: &'static str,
    value: &'a str,
    field: ConnectionField,
    secure: bool,
) -> Element<'a, Message> {
    column![
        muted(label),
        text_input(placeholder, value)
            .on_input(move |value| Message::ConnectionInput(field, value))
            .secure(secure)
            .padding(11)
            .size(13)
            .style(style::input)
    ]
    .spacing(7)
    .into()
}

fn modal_view<'a>(app: &'a App, modal: &'a Modal, viewport: iced::Size) -> Element<'a, Message> {
    let (title, body, buttons): (String, Element<'a, Message>, Element<'a, Message>) = match modal {
        Modal::Connection(draft) => {
            let fields = column![
                muted("이름을 지정하고 Redis 서버에 연결하세요."),
                form_input(
                    "연결 이름",
                    "예: 개발 서버",
                    &draft.name,
                    ConnectionField::Name,
                    false
                ),
                row![
                    container(form_input(
                        "호스트",
                        "127.0.0.1",
                        &draft.host,
                        ConnectionField::Host,
                        false
                    ))
                    .width(Length::FillPortion(3)),
                    container(form_input(
                        "포트",
                        "6379",
                        &draft.port,
                        ConnectionField::Port,
                        false
                    ))
                    .width(Length::FillPortion(1))
                ]
                .spacing(14),
                form_input(
                    "사용자 이름 · 선택",
                    "기본 인증은 비워두세요",
                    &draft.username,
                    ConnectionField::Username,
                    false
                ),
                form_input(
                    "비밀번호 · 선택",
                    "비밀번호",
                    &draft.password,
                    ConnectionField::Password,
                    true
                ),
                row![
                    container(form_input(
                        "DB 번호",
                        "0",
                        &draft.db,
                        ConnectionField::Db,
                        false
                    ))
                    .width(130),
                    space::horizontal()
                ]
                .spacing(14),
                checkbox(draft.remember)
                    .label("비밀번호를 Windows 자격 증명에 저장")
                    .text_size(12)
                    .on_toggle(Message::Remember),
                muted("조회 전용으로 연결합니다. Redis 데이터와 TTL은 변경하지 않습니다."),
                muted("‘저장만’은 접속을 시도하지 않고 연결 목록에 등록합니다."),
            ]
            .spacing(16);
            let buttons = row![
                action(
                    "연결 테스트",
                    Icon::Link,
                    (!app.connecting).then_some(Message::SubmitConnection(true)),
                    Button::Secondary
                ),
                space::horizontal(),
                action("저장만", Icon::Save, (!app.connecting).then_some(Message::SaveConnection), Button::Secondary),
                action(
                    if app.connecting {
                        "연결 중…"
                    } else {
                        "저장하고 연결"
                    },
                    Icon::Check,
                    (!app.connecting).then_some(Message::SubmitConnection(false)),
                    Button::Primary
                )
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            ("Redis 연결".into(), fields.into(), buttons.into())
        }
        Modal::DeleteConnection(profile) => (
            "저장된 연결 삭제".into(),
            column![
                strong(&profile.name, 17.0),
                muted(format!("{}:{} / DB {}", profile.host, profile.port, profile.db)),
                text("이 PC에 저장한 연결 정보, 비밀번호와 이 연결의 즐겨찾기를 삭제합니다.").size(13),
                muted("Redis 서버의 키와 값은 삭제하지 않습니다. 사용 중인 연결이면 접속을 종료합니다."),
            ].spacing(14).into(),
            row![space::horizontal(), action("연결 삭제", Icon::Trash, Some(Message::DeleteConnection), Button::Danger)].into(),
        ),
        Modal::NewKey(draft) => {
            let body=column![muted(format!("{} / DB {}",app.name(),app.db)),
                text_input("키 이름 · 예: user:1004",&draft.key).on_input(Message::NewKeyName).padding(11).style(style::input),
                row![pick_list(Kind::CREATABLE,Some(draft.kind),Message::NewKeyKind).padding(10).text_size(12),
                    text_input("TTL · 초 / 비우면 만료 없음",&draft.ttl).on_input(Message::NewKeyTtl).padding(11).size(12).style(style::input)].spacing(12),
                muted(if draft.kind==Kind::String{"String은 입력한 텍스트 그대로 저장합니다."}else if draft.kind==Kind::Stream{"첫 항목의 필드와 문자열 값을 JSON 객체로 입력하세요."}else{"컬렉션의 값은 문자열로 입력하세요. Sorted Set의 score도 숫자 문자열을 사용합니다."}),
                text_editor(&draft.content).font(Font::MONOSPACE).height(250).padding(14).size(13).on_action(Message::NewKeyEditor).style(style::editor).highlight("json",iced::highlighter::Theme::Base16Ocean),
            ].spacing(14);
            (
                "새 키 만들기".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        "키 생성",
                        Icon::Plus,
                        Some(Message::CreateKey),
                        Button::Primary
                    )
                ]
                .into(),
            )
        }
        Modal::ConfirmSave => {
            let mut body = column![
                muted(format!("{} / DB {}", app.name(), app.db)),
                text(app.tab().map(|t| t.snapshot.key.as_str()).unwrap_or("")).size(16),
                muted("변경 내용을 확인하세요. 기존 만료 시각은 유지됩니다.")
            ]
            .spacing(12);
            if let Some(tab) = app.tab() {
                body = body.push(container(comparison(tab)).height(330));
            }
            (
                "변경 내용 저장".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action("저장", Icon::Save, Some(Message::Save), Button::Primary)
                ]
                .into(),
            )
        }
        Modal::DeleteKey => {
            let body = column![
                muted(format!("{} / DB {}", app.name(), app.db)),
                strong(
                    app.tab()
                        .map(|t| t.snapshot.key.clone())
                        .unwrap_or_default(),
                    17.0
                ),
                text("이 키와 값을 삭제합니다. 삭제한 데이터는 복구할 수 없습니다.").size(13)
            ]
            .spacing(16);
            (
                "키 삭제".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        "키 삭제",
                        Icon::Trash,
                        Some(Message::Delete),
                        Button::Danger
                    )
                ]
                .into(),
            )
        }
        Modal::Ttl(input) => {
            let body = column![
                muted(format!(
                    "현재 TTL: {}",
                    app.tab()
                        .map(|t| format_ttl(t.snapshot.ttl_now()))
                        .unwrap_or_default()
                )),
                text_input("새 TTL · 초 단위", input)
                    .on_input(Message::TtlInput)
                    .on_submit(Message::ApplyTtl)
                    .padding(12)
                    .style(style::input),
                muted("지금부터 적용할 초를 입력하세요. 비워두면 만료를 해제합니다.")
            ]
            .spacing(16);
            (
                "TTL 변경".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        if input.trim().is_empty() {
                            "만료 해제"
                        } else {
                            "TTL 적용"
                        },
                        Icon::Clock,
                        Some(Message::ApplyTtl),
                        Button::Primary
                    )
                ]
                .into(),
            )
        }
        Modal::Discard(_) => {
            let body = column![
                text("저장하지 않은 변경 내용이 있습니다.").size(15),
                muted("계속하면 해당 변경 내용을 버립니다.")
            ]
            .spacing(14);
            (
                "변경 내용 확인".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        "변경 버리고 계속",
                        Icon::Close,
                        Some(Message::ConfirmDiscard),
                        Button::Danger
                    )
                ]
                .into(),
            )
        }
        Modal::CollectionItem(draft) => {
            let kind = app
                .tab()
                .map(|t| t.snapshot.data.kind())
                .unwrap_or(Kind::Other);
            let mut body =
                column![muted("편집 내용에 반영한 후 메인 화면에서 저장하세요.")].spacing(14);
            if matches!(kind, Kind::Hash | Kind::ZSet) {
                body = body
                    .push(muted(if kind == Kind::Hash {
                        "필드 이름"
                    } else {
                        "멤버"
                    }))
                    .push(
                        text_input(
                            if kind == Kind::Hash {
                                "필드"
                            } else {
                                "멤버"
                            },
                            &draft.field,
                        )
                        .on_input(Message::ItemField)
                        .padding(11)
                        .style(style::input),
                    );
            } else if kind == Kind::List {
                body = body.push(muted(if draft.locator.is_some() {
                    format!("인덱스 {}", draft.field)
                } else {
                    "목록의 마지막에 추가합니다.".into()
                }));
            }
            body = body
                .push(muted(if kind == Kind::ZSet { "점수" } else { "값" }))
                .push(
                    text_editor(&draft.value)
                        .height(220)
                        .font(Font::MONOSPACE)
                        .size(13)
                        .padding(14)
                        .on_action(Message::ItemValue)
                        .style(style::editor),
                );
            (
                if draft.locator.is_some() {
                    "항목 편집"
                } else {
                    "항목 추가"
                }
                .into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        "편집 내용에 반영",
                        Icon::Check,
                        Some(Message::ApplyItem),
                        Button::Primary
                    )
                ]
                .into(),
            )
        }
        Modal::StreamAdd(content) => {
            let body = column![
                muted("새 항목의 필드와 문자열 값을 입력하세요. ID는 서버가 생성합니다."),
                text_editor(content)
                    .font(Font::MONOSPACE)
                    .size(13)
                    .padding(14)
                    .height(260)
                    .on_action(Message::StreamEditor)
                    .style(style::editor)
                    .highlight("json", iced::highlighter::Theme::Base16Ocean)
            ]
            .spacing(14);
            (
                "Stream 항목 추가".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        "항목 추가",
                        Icon::Plus,
                        Some(Message::SubmitStreamEntry),
                        Button::Primary
                    )
                ]
                .into(),
            )
        }
        Modal::StreamDelete(id) => (
            "Stream 항목 삭제".into(),
            column![
                strong(id, 16.0),
                muted("이 항목을 영구 삭제합니다. Stream의 다른 항목은 유지됩니다.")
            ]
            .spacing(14)
            .into(),
            row![
                space::horizontal(),
                action(
                    "항목 삭제",
                    Icon::Trash,
                    Some(Message::ConfirmStreamDelete),
                    Button::Danger
                )
            ]
            .into(),
        ),
        Modal::Help => {
            let body=column![strong("키보드 단축키",15.0),
                text("Ctrl+L     키 검색으로 이동\nCtrl+F     값 내 검색으로 이동\nF5         현재 값 새로고침\nEsc        대화상자 닫기").font(Font::MONOSPACE).size(13).line_height(1.9),
                line(),muted("키 검색은 user:*, session:?, *cache* 같은 Redis 패턴을 지원합니다."),
                muted("검색 결과는 최대 5,000개, 컬렉션 미리보기는 최대 500개입니다. 큰 데이터와 바이너리 값은 조회 전용으로 표시합니다."),
                muted("현재 버전은 단일 Redis 서버에 직접 연결하는 조회 전용 앱입니다. 콘솔에서도 쓰기 명령을 실행할 수 없습니다."),
                muted("연결과 즐겨찾기는 이 PC에 저장합니다. 데이터 업로드, 사용 통계 전송, 자동 업데이트 기능은 없습니다."),
                muted("SSH 터널, TLS, Cluster, Sentinel은 아직 지원하지 않습니다."),
            ].spacing(14);
            (
                "Redis Manager 도움말".into(),
                body.into(),
                row![
                    space::horizontal(),
                    action(
                        "확인",
                        Icon::Check,
                        Some(Message::ModalClose),
                        Button::Primary
                    )
                ]
                .into(),
            )
        }
    };
    let header = row![
        strong(title, 20.0),
        space::horizontal(),
        icon_button(
            Icon::Close,
            "닫기",
            (!app.connecting).then_some(Message::ModalClose)
        )
    ]
    .align_y(Alignment::Center);
    let mut scroll_content = column![body].spacing(12).width(Fill);
    if let Some(error) = &app.modal_error {
        scroll_content = scroll_content.push(text(error).size(12).color(
            if error.starts_with("연결 테스트 성공") {
                style::ACCENT
            } else {
                style::DANGER
            },
        ));
    }
    // The header and actions remain visible; only the form scrolls on small/high-DPI screens.
    let form_height = (viewport.height - 214.0).max(80.0);
    let content = column![
        header,
        line(),
        container(scrollable(scroll_content).height(iced::Shrink)).max_height(form_height),
        line(),
        row![
            button(text("취소").size(13))
                .padding([10, 16])
                .on_press_maybe((!app.connecting).then_some(Message::ModalClose))
                .style(|_, s| style::button(Button::Ghost, s)),
            buttons
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(16);
    container(content)
        .padding(20)
        .width((viewport.width - 32.0).clamp(0.0, 680.0))
        .max_height((viewport.height - 32.0).max(0.0))
        .style(style::modal)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::{layout::Limits, widget::Tree};

    #[test]
    fn connection_actions_stay_inside_small_windows_with_long_errors() {
        let (mut app, _) = App::new();
        let _ = app.update(Message::OpenConnection(None));
        app.modal_error = Some("연결하지 못했습니다. 호스트와 포트를 확인해주세요. ".repeat(30));
        let modal = app.modal.as_ref().unwrap();
        let renderer = iced::Renderer::new(Font::with_name("Malgun Gothic"), iced::Pixels(14.0));
        for height in [480.0, 540.0, 600.0, 720.0, 900.0] {
            let viewport = iced::Size::new(900.0, height);
            let mut widget = modal_view(&app, modal, viewport);
            let mut tree = Tree::new(&widget);
            let node = widget.as_widget_mut().layout(
                &mut tree,
                &renderer,
                &Limits::new(iced::Size::ZERO, viewport),
            );
            let column = &node.children()[0];
            let actions = column.children().last().unwrap();
            let actions_bottom = column.bounds().y + actions.bounds().y + actions.size().height;
            assert!(
                node.size().height <= height - 32.0 + 0.5,
                "dialog overflows {height}px viewport"
            );
            assert!(
                actions_bottom <= node.size().height - 20.0 + 0.5,
                "connection actions are clipped at {height}px"
            );
        }
    }
}
