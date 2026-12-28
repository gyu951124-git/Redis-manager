# Redis Manager

Rust와 Iced로 만든 **Windows 데스크톱 앱**입니다. React, HTML, WebView, Electron 또는 별도 웹 서버를 사용하지 않습니다. Iced의 `tiny-skia` 렌더러로 화면을 그립니다.

## 설치해서 사용하기

[Windows 설치 파일 다운로드 · 0.1.1](https://raw.githubusercontent.com/gyu951124-git/Redis-manager/main/downloads/RedisManager-0.1.1-setup-x64.exe)

내려받은 `RedisManager-0.1.1-setup-x64.exe`를 더블클릭하고 한국어 설치 안내를 따라가세요. 기존 사용자는 실행 중인 앱을 종료한 뒤 새 설치 파일을 실행하면 됩니다. 설치 후 시작 메뉴의 **Redis Manager** 또는 바탕 화면 아이콘에서 실행합니다. PowerShell이나 Rust 개발 도구는 필요하지 않습니다.

0.1.1에서는 연결 추가 창의 입력란을 누르면 화면이 검게 덮이는 문제를 수정했습니다. 작은 창에서는 대화상자 본문만 스크롤하고 저장·연결 버튼은 유지합니다. [재현 원인과 설치본 검증 결과](docs/qa/0.1.1.md)를 확인할 수 있습니다.

현재 사용자 계정에 설치하며 기본 경로는 `%LOCALAPPDATA%\Programs\Redis Manager`입니다. Windows 설정의 **앱 > 설치된 앱**에서 제거할 수 있습니다. 제거 후에도 사용자가 저장한 연결 설정과 자격 증명은 유지됩니다.

## 개발용 실행

이 작업 폴더에서:

```powershell
.\dev.ps1 run
```

배포용 실행 파일 만들기:

```powershell
.\dev.ps1 build -Release
```

생성되는 `target\release\redis-manager.exe`를 실행합니다. Redis 서버를 이 PC에 설치할 필요는 없습니다. 첫 실행은 **데모 모드**이며, 연결 추가에서 호스트·포트·인증 정보를 입력하면 실제 서버에 접속합니다.

개발용·배포용 실행 파일 모두 별도 콘솔 창 없이 앱 창만 표시합니다.

앱 아이콘은 실행 파일에 내장되며, 창·작업 표시줄·앱 상단에도 동일한 디자인을 사용합니다. `assets/redis-manager.svg`가 원본이며 `build.rs`가 16~256px 크기의 ICO와 창 아이콘을 생성합니다. PNG·ICO 미리보기도 `assets`에 있습니다.

프로젝트의 `.tools`에 준비된 Rust/GNU 도구를 `dev.ps1`이 자동으로 사용합니다. 다른 개발 PC에서는 Rust stable과 Windows C++ 빌드 도구(MSVC)를 설치한 뒤 일반 `cargo run`도 사용할 수 있습니다. 개발 도구는 실행 파일을 사용하는 PC에는 필요하지 않습니다.

설치 파일을 다시 만들 때는 NSIS 3을 설치한 개발 환경에서 실행합니다.

```powershell
.\package.ps1
```

최적화된 실행 파일을 빌드한 뒤 한국어 설치 파일을 `dist`에 생성합니다. 이미 release 빌드가 있으면 `.\package.ps1 -SkipBuild`로 패키징할 수 있습니다.

## 기능

- 시안에 맞춘 다크 테마, 크기 조절 가능한 서버·키·편집기 패널
- 연결 프로필, 인증, DB 선택, 연결 테스트, 읽기 전용 모드
- 비밀번호를 설정 파일에 기록하지 않고 Windows 자격 증명에 선택적으로 보관
- `SCAN` 기반 패턴 검색, 자료형 필터, 검색 중단·계속, 결과 페이지
- String, Hash, List, Set, Sorted Set, Stream 조회
- Hash/List/Set/Sorted Set의 표에서 항목 추가·편집·제거, 컬렉션의 JSON 편집
- String의 텍스트·JSON 편집, JSON 정렬, 변경 전후 비교, 실행 취소·다시 실행
- Stream의 항목 추가·삭제 (기존 Stream을 재생성하지 않음)
- 키 생성·삭제, TTL 변경·해제, 키·값 복사, 즐겨찾기, 최근 키, 최대 8개 편집 탭
- 현재 연결의 DB를 사용하는 명령어 콘솔
- 비동기 네트워크 처리, 요청 제한 시간, 오래된 검색·조회 응답 무시

컬렉션 편집 형식:

```json
// Hash: 필드와 값은 문자열
{ "name": "홍길동", "role": "admin" }

// List / Set: 문자열 배열
[ "first", "second" ]

// Sorted Set: score는 숫자 문자열
[ { "member": "user:1001", "score": "100" } ]
```

위 설명용 주석은 실제 JSON에는 포함하지 않습니다. String 안의 JSON과 Redis JSON 모듈 자료형은 별개입니다. 현재 Redis JSON 모듈 자료형은 편집하지 않습니다.

## 저장 동작

저장 전에 변경 전후를 확인합니다. 실제 저장은 전용 연결에서 `WATCH` 후 최신 값을 다시 확인하고, `MULTI`/`EXEC`로 처리합니다. 조회 이후 값이 바뀌었거나 키가 만료되었으면 저장을 중단합니다. 값 편집은 **저장 시점 서버에 설정된 만료 시각**을 보존합니다.

Hash/List/Set/Sorted Set은 편집 가능한 범위 내의 **전체 컬렉션을 교체**합니다. 빈 컬렉션 저장은 거부하며 키 삭제를 별도로 사용합니다. Stream은 개별 항목 명령으로 처리합니다.

연결이 끊겨 쓰기 성공 여부를 알 수 없으면 다시 실행하기 전에 새로고침하도록 표시합니다. 콘솔로 실행한 변경은 열린 편집기에서 F5로 다시 조회해야 합니다.

## 현재 범위

- Windows 10/11, 단일 Redis 서버에 직접 TCP 연결, Redis 6.2 이상을 대상으로 합니다.
- SSH 터널·TLS·Cluster·Sentinel·Pub/Sub·모듈 자료형 편집은 아직 지원하지 않습니다.
- 키 검색 결과 최대 5,000개, 목록 페이지 100개, 컬렉션 미리보기 최대 500개입니다.
- String 미리보기와 편집 문서는 최대 2 MiB입니다. 큰 값·일부만 읽은 컬렉션·UTF-8이 아닌 값은 덮어쓰기를 막습니다. UTF-8이 아닌 키 이름은 목록에서 건너뜁니다.
- 컬렉션 항목 수 제한과 네트워크 응답 바이트 제한은 다릅니다. 큰 필드가 있는 컬렉션이나 직접 콘솔 명령은 큰 응답을 받을 수 있습니다.
- 화면의 비교 보기는 앞 200줄을 나란히 표시합니다.
- 콘솔은 일반 조회·편집 명령만 허용합니다. 서버 관리, 전체 삭제, Lua 실행, 구독 및 차단 명령은 지원하지 않습니다.

## 단축키

| 키 | 동작 |
| --- | --- |
| Ctrl+L | 키 검색 |
| Ctrl+F | 값 안에서 검색 |
| Ctrl+S | 변경 내용 확인 후 저장 |
| Ctrl+N | 새 키 |
| Ctrl+Z / Ctrl+Y | 실행 취소 / 다시 실행 |
| F5 | 현재 값 새로고침 |
| Esc | 대화상자 닫기 |

## 검증

```powershell
.\dev.ps1 check
.\dev.ps1 test
.\dev.ps1 fmt
.\dev.ps1 clippy
```

별도의 로컬 테스트 Redis에 연결하는 통합 테스트는 기본 실행에서 제외됩니다. 운영 Redis에 연결하지 않도록 호스트를 `127.0.0.1`로 고정하고, 고유한 테스트 접두사의 키만 생성·삭제합니다.

```powershell
# 해당 포트에 별도의 로컬 테스트 Redis를 먼저 실행하세요.
.\dev.ps1 test -Live -RedisTestPort 6398
```

## 파일 구성

- `src/main.rs`: 네이티브 창과 실행 설정
- `build.rs`, `assets/redis-manager.svg`: 앱 아이콘 생성과 Windows 실행 파일 리소스
- `package.ps1`, `installer/redis-manager.nsi`: Windows 설치 파일 생성
- `src/app.rs`: 화면 상태, 탭·대화상자·비동기 작업·단축키
- `src/ui.rs`, `src/style.rs`: 화면 구성, 색상, 아이콘
- `src/backend.rs`: Redis 연결, 검색·조회·저장, 데모 데이터, 통합 테스트
- `src/model.rs`: 자료형, 편집 검증, TTL 처리
- `src/storage.rs`: 설정 파일과 Windows 자격 증명

설정 위치는 Windows 사용자별 `%APPDATA%\Personal\RedisManager\config\settings.json`에 해당하며, 실제 위치는 `directories`의 Windows 경로 규칙을 따릅니다. 테스트용으로 `REDIS_MANAGER_CONFIG_DIR`을 지정하면 해당 폴더의 `settings.json`을 사용합니다. 비밀번호를 저장하는 Windows 자격 증명의 식별자는 별도로 유지됩니다.
