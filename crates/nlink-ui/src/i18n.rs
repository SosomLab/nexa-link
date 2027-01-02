//! 창의 글 — 영어가 기본이고 한국어를 덧붙인다(사용자 2026-12-27 · 형제 nexa-clip `nclip-core::i18n`과 같은 모양).
//!
//! 한 키 = 한 줄 두 언어([`catalog!`])라 빠진 글과 어긋난 글이 한눈에 보인다. 새 글 = 줄 하나.
//! 언어는 프로세스에 하나다([`set_lang`]) — 창을 띄울 때만 정한다. `--dump` · `--press`는 정하지 않으므로
//! 언제나 영어로 찍는다(스크립트와 시험이 읽는 글이 OS 언어에 따라 바뀌지 않게).
//! 에이전트 · OS가 준 글(오류 원문 · 서비스 이름)은 옮기지 않는다. 연결 · 릴레이의 상태는 낱말이 아니라 값으로
//! 오므로 창이 제 글로 적는다([`link_word`] · [`relay_word`]).

use std::sync::atomic::{AtomicU8, Ordering};

use crate::prefs::LangMode;

/// 글의 언어.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Lang {
    #[default]
    En,
    Ko,
}

static LANG: AtomicU8 = AtomicU8::new(0);

/// 이 프로세스의 언어를 정한다.
pub(crate) fn set_lang(lang: Lang) {
    LANG.store(lang as u8, Ordering::Relaxed);
}

fn current() -> Lang {
    if LANG.load(Ordering::Relaxed) == Lang::Ko as u8 {
        Lang::Ko
    } else {
        Lang::En
    }
}

/// 설정(`ui.lang`)과 OS의 화면 언어(주 언어 태그 · 모르면 `None`)로 쓸 언어를 정한다.
pub(crate) fn resolve(mode: LangMode, os: Option<&str>) -> Lang {
    match mode {
        LangMode::En => Lang::En,
        LangMode::Ko => Lang::Ko,
        LangMode::System if os == Some("ko") => Lang::Ko,
        LangMode::System => Lang::En,
    }
}

macro_rules! catalog {
    ($($name:ident => $en:literal, $ko:literal;)*) => {
        /// 화면에 나오는 글의 키.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(crate) enum Msg { $($name),* }

        impl Msg {
            #[cfg(test)]
            const ALL: &'static [Msg] = &[$(Msg::$name),*];

            /// `[영어, 한국어]`.
            const fn row(self) -> [&'static str; 2] {
                match self { $(Msg::$name => [$en, $ko]),* }
            }
        }
    };
}

catalog! {
    // 버튼.
    Start => "Start", "시작";
    Stop => "Stop", "중지";
    Revoke => "Revoke", "회수";
    Connect => "Connect", "연결";
    Disconnect => "Disconnect", "끊기";
    Open => "Open", "열기";
    Opened => "opened {} at {} in this PC's remote program", "{} · {} — 이 PC의 원격 프로그램으로 열었습니다";
    LinkGone => "that connection is no longer there", "그 연결이 이제 없습니다";
    NotOpened => "not opened: {}", "열지 못했습니다: {}";
    WhereLinks => "outgoing connections", "나가는 연결";
    Linked => "{} of {} is at {} on this PC ({})", "{} · 기기 {} — 이 PC의 {}로 접속합니다({})";
    Unlinked => "disconnected {} of {}", "끊었습니다: {} · 기기 {}";
    NothingToUnlink => "nothing to disconnect for {} (it was already gone)", "기기 {}에서 끊을 것이 없습니다(이미 없습니다)";
    LinkConnecting => "connecting", "연결 중";
    LinkOpening => "opening", "여는 중";
    LinkDirect => "direct", "직접 연결";
    LinkRefused => "refused", "거절됨";
    LinkUnavailable => "unavailable", "서비스에 닿지 못함";
    LinkRetrying => "retrying", "다시 시도 중";
    LinkStopped => "stopped", "멈춤";
    NoLinkLine => "no link line", "연결 줄이 없음";
    RelayConnecting => "connecting", "연결 중";
    RelayConnected => "connected", "연결됨";
    RelayRefused => "refused", "거절됨";
    RelayFailing => "failing", "실패 · 다시 시도 중";
    RelayDisplaced => "displaced", "자리 내줌 · 같은 신원을 쓰는 다른 프로그램";
    Links => "Outgoing connections ({})", "나가는 연결 ({})";
    ConnectTo => "Connect to a device", "기기에 연결";
    Add => "Add", "추가";
    AddLine => "add a device: ID or name, a name to give it (optional), then rdp / vnc / ssh (nexa-link allow, alias)", "기기 추가: ID나 이름, 붙일 이름(선택), 그리고 rdp / vnc / ssh (nexa-link allow, alias)";
    AddNamePlaceholder => "Name", "이름";
    AddBadName => "not added - the name: {}", "추가하지 않았습니다 - 이름: {}";
    AddNamed => "{}, named {}", "{}, 이름 {}";
    AddNamedMoved => "{}, named {} (the name was on {})", "{}, 이름 {} (이 이름은 {}에 붙어 있었습니다)";
    AddNotNamed => "{}, but the name {} was not set: {}", "{} - 그러나 이름 {}은(는) 붙이지 못했습니다: {}";
    AddPlaceholder => "Device ID or name", "기기 ID나 이름";
    AddNeedsDevice => "type a device ID or a name first", "먼저 기기 ID나 이름을 적으세요";
    AddNotADevice => "that is not a device ID or a name", "기기 ID나 이름이 아닙니다";
    AddBadDevice => "not added: {}", "추가하지 않았습니다: {}";
    AddDone => "allowed {} for {}", "{} 허용: {}";
    AddAlready => "{} was already allowed (nothing changed)", "{}은(는) 이미 허용돼 있습니다(바뀐 것 없음)";
    AddFailed => "not added: {}", "추가하지 못했습니다: {}";
    // 시킨 일의 결과.
    LastAction => "Last action - {}: {}", "마지막 동작 - {}: {}";
    WhereStatus => "status", "상태";
    WhereList => "list", "목록";
    NotReached => "not done; could not reach the agent: {}", "되지 않았습니다. 에이전트에 닿지 못했습니다: {}";
    NotConfirmed => "could not confirm ({}); check the {} below", "확인하지 못했습니다({}). 아래 {}에서 확인하세요";
    Refused => "not done; the agent answered: {}", "되지 않았습니다. 에이전트의 답: {}";
    StartIsNoRequest => "not done; starting is not a request to a running agent", "되지 않았습니다. 시작은 떠 있는 에이전트에 보내는 요청이 아닙니다";
    Stopping => "the agent is stopping", "에이전트를 끝내는 중입니다";
    PartlyRevoked => "only partly done (revoked {} for {}); then: {}", "일부만 됐습니다(회수: {} · 기기 {}). 그 뒤: {}";
    Revoked => "revoked {} for {}", "회수했습니다: {} · 기기 {}";
    RevokedAll => "revoked everything for {}", "기기 {}의 허용을 모두 회수했습니다";
    NothingToRevoke => "nothing to revoke for {} (it was already gone)", "기기 {}에서 회수할 것이 없습니다(이미 없습니다)";
    StartIsService => "not done; this is the installed service - start it with the system's service tools", "되지 않았습니다. 설치된 서비스입니다 - OS의 서비스 도구로 시작하세요";
    StartUnderWay => "not done; a start is already under way - see the status below", "되지 않았습니다. 이미 시작하는 중입니다 - 아래 상태를 보세요";
    CouldNotRun => "not done; could not run {}: {}", "되지 않았습니다. {}을(를) 실행하지 못했습니다: {}";
    EndedRightAway => "not done; the agent ended right away ({}) - run 'nexa-link expose' in a terminal to see why", "되지 않았습니다. 에이전트가 곧바로 끝났습니다({}) - 터미널에서 'nexa-link expose'를 실행해 까닭을 보세요";
    NowRunning => "the agent is running ({})", "에이전트가 실행 중입니다({})";
    EndedBecause => "not done; the agent ended right away: {}", "되지 않았습니다. 에이전트가 곧바로 끝났습니다: {}";
    StartedNoAnswer => "started {}, but it has not answered yet; check the status below", "{}을(를) 띄웠지만 아직 답이 없습니다. 아래 상태를 확인하세요";
    // 상태 화면.
    Agent => "Agent", "에이전트";
    Folder => "folder  {}", "폴더  {}";
    Asking => "asking the agent...", "에이전트에 묻는 중...";
    CannotTell => "cannot tell whether it is running", "실행 중인지 알 수 없습니다";
    NotRunning => "not running", "꺼져 있음";
    StartHint => "Start runs 'nexa-link expose' for this folder", "시작은 이 폴더로 'nexa-link expose'를 띄웁니다";
    Running => "running  {}", "실행 중  {}";
    Id => "id  {}", "ID  {}";
    CopyAlias => "alias", "별칭";
    CopyFull => "full", "전체";
    CopiedAlias => "Copied the alias: {}", "별칭을 복사했습니다: {}";
    CopiedFull => "Copied the full ID", "전체 ID를 복사했습니다";
    CopyFailed => "could not copy: {}", "복사하지 못했습니다: {}";
    CopyNoTool => "(`nexa-link id` prints the full ID)", "(`nexa-link id`가 전체 ID를 보여 줍니다)";
    Version => "version  {}", "버전  {}";
    Relays => "Relays ({})", "릴레이 ({})";
    NoRelay => "none set (peers need this device's address)", "설정 없음(상대가 이 기기의 주소를 알아야 합니다)";
    Sessions => "Sessions ({})", "세션 ({})";
    NoOne => "no one is connected", "연결된 기기가 없습니다";
    UdpSending => "  sending", "  보내는 중";
    UdpHeld => "  held (udp.direct_guard)", "  막힘 (udp.direct_guard)";
    Allowed => "Allowed devices", "허용된 기기";
    AllowedCount => "Allowed devices ({})", "허용된 기기 ({})";
    AllowListUnread => "could not read the allow list: {}", "허용 목록을 읽지 못했습니다: {}";
    NoneAllowed => "no device is allowed yet (nexa-link allow <id> <service>)", "아직 허용된 기기가 없습니다(nexa-link allow <id> <service>)";
    Expired => "expired", "만료됨";
    TimeLeft => "{} left", "{} 남음";
    MoreNotShown => "... {} more lines are not shown", "... {}줄은 보이지 않습니다";
    LinesAbove => "... {} lines above (scroll up)", "... 위로 {}줄 (위로 스크롤)";
    LinesBelow => "... {} more lines (scroll down)", "... 아래로 {}줄 (아래로 스크롤)";
    // 설정 화면.
    Settings => "Settings", "설정";
    Theme => "Theme", "테마";
    Language => "Language", "언어";
    ConfirmTime => "Time to press Stop or Revoke again", "중지 · 회수를 다시 누를 시간";
    // 형제 nexa-sql · nexa-dir3의 테마 이름과 같다.
    Light => "Light", "라이트";
    Dark => "Dark", "다크";
    SettingsNotSaved => "Not saved: {}", "저장하지 못했습니다: {}";
    SettingsNowhere => "no settings folder for this user", "이 사용자의 설정 폴더가 없습니다";
    SettingsFileProblem => "ui.conf - not used: {}", "ui.conf - 쓰지 못했습니다: {}";
    SettingsFileProblems => "ui.conf - not used: {} (and {} more)", "ui.conf - 쓰지 못했습니다: {} (외 {}개)";
    CatGeneral => "General", "일반";
    CatBehavior => "Behavior", "동작";
    CatStartup => "Startup", "시작";
    CatNetwork => "Network", "네트워크";
    // 나무의 작은 분류(언어는 항목 이름 `Language`를 같이 쓴다).
    CatAppearance => "Appearance", "모양";
    CatConfirmation => "Confirmation", "확인";
    CatNotices => "Copy & notices", "복사와 알림";
    CatScrolling => "Scrolling & menus", "스크롤과 메뉴";
    CatLogin => "At login", "로그인할 때";
    CatRelay => "Relay", "릴레이";
    // 설정 창의 아래 막대와 안내 줄(형제 nexa-dir3의 설정 창과 같은 글).
    AdvancedSwitch => "Advanced", "고급";
    AdvancedSwitchDesc => "Show advanced settings in the settings window", "설정 창에 고급 항목을 보입니다";
    AdvancedHidden => "{} advanced setting(s) hidden \u{2014} turn on Advanced", "고급 설정 {}개 숨김 \u{2014} 고급을 켜세요";
    ChangedSwitch => "Changed", "변경";
    EditJson => "Edit JSON\u{2026}", "JSON 편집\u{2026}";
    CloseSettings => "Close", "닫기";
    JsonOpened => "Opened {} \u{2014} saved changes are applied", "{}을(를) 열었습니다 \u{2014} 저장하면 반영됩니다";
    JsonReloaded => "Applied {}: {} changed, {} skipped", "반영했습니다 {}: {}개 바뀜 \u{00b7} {}개 건너뜀";
    SearchSettings => "Search settings", "설정 검색";
    NoSettingMatches => "No setting matches '{}'", "'{}'에 맞는 설정이 없습니다";
    LanguageDesc => "Language of this window", "이 창의 언어";
    ThemeDesc => "Follow the system or pick one", "시스템을 따르거나 하나를 고릅니다";
    SystemChoice => "System ({})", "시스템 ({})";
    // 언어의 이름은 늘 그 언어 자신의 말이다(번역하지 않는다 — 형제 nsql-i18n `endonym`).
    LangEnglish => "English", "English";
    LangKorean => "한국어", "한국어";
    DockIcon => "Show Dock icon", "Dock 아이콘 표시";
    CloseToTray => "Keep running in tray when closed", "창을 닫아도 트레이에 남기";
    CloseToTrayDesc => "Closing the window hides it to the tray instead of quitting, while the tray icon is there. Off: closing quits this window (the agent keeps running).", "트레이 아이콘이 있는 동안, 창을 닫으면 종료 대신 트레이로 숨습니다. 끄면 닫을 때 이 창이 끝납니다(에이전트는 계속 실행됩니다).";
    DockIconDesc => "macOS only: off hides the app from the Dock and Cmd+Tab while its menu bar icon is there. Open the window from that icon.", "macOS 전용: 끄면 메뉴 막대 아이콘이 있는 동안 Dock과 Cmd+Tab에서 앱이 사라집니다. 창은 그 아이콘에서 엽니다.";
    DockNoTray => "The menu bar icon is not there, so the Dock icon stays.", "메뉴 막대 아이콘이 없어 Dock 아이콘을 그대로 둡니다.";
    ConfirmDesc => "How long Stop, Revoke and Disconnect wait for the second press, in milliseconds", "중지 · 회수 · 끊기가 두 번째 누름을 기다리는 시간(ms)";
    CopyTime => "Copy check mark time", "복사 체크 표시 시간";
    CopyTimeDesc => "How long a copy button shows its check mark, in milliseconds", "복사 버튼이 체크 표시를 보이는 시간(ms)";
    FlashHold => "Notice time", "알림 표시 시간";
    FlashHoldDesc => "How long a notice such as 'Copied' stays before it fades, in milliseconds", "'복사했습니다' 같은 알림이 사라지기 전에 머무는 시간(ms)";
    Transparency => "Window transparency while focused (%)", "창 투명도 - 포커스 있을 때(%)";
    TransparencyDesc => "Transparency of the main window while it (or the settings window) has focus: 0 = opaque, up to 90. The settings window uses this value too. Not available on Wayland.", "주 창(또는 설정 창)에 포커스가 있는 동안의 투명도입니다(0 = 불투명 · 최대 90). 설정 창도 이 값을 씁니다. Wayland에서는 쓸 수 없습니다.";
    TransparencyBlur => "Window transparency while unfocused (%)", "창 투명도 - 포커스 없을 때(%)";
    TransparencyBlurDesc => "When focus moves to another app the main window becomes this transparent (0 = opaque, up to 90). Applied as focus leaves and restored when it returns.", "다른 앱으로 포커스가 가면 주 창이 이만큼 투명해집니다(0 = 불투명 · 최대 90). 포커스가 떠나면 적용되고 돌아오면 복원됩니다.";
    DialogKeepsActive => "The settings window keeps the main window active", "설정 창이 열려 있을 때 주 창을 활성으로 유지";
    DialogKeepsActiveDesc => "On: while the settings window has focus, the main window counts as active and keeps the focused transparency. Off: it gets the unfocused transparency.", "켜면 설정 창에 포커스가 있어도 주 창을 활성으로 보아 포커스 있을 때 투명도를 유지합니다. 끄면 포커스 없을 때 투명도를 적용합니다.";
    Scrollbars => "Scrollbars", "스크롤바 표시";
    ScrollbarsDesc => "auto = show while scrolling and hide a moment later (default) · always = keep the scrollbar visible.", "auto = 스크롤할 때만 보이고 잠시 뒤 숨김(기본) · always = 스크롤바를 항상 표시.";
    ScrollbarAuto => "While scrolling", "스크롤 동작 때만";
    ScrollbarAlways => "Always", "항상 표시";
    ScrollbarHideMs => "Scrollbar hide delay (ms)", "스크롤바 숨김 지연(ms)";
    ScrollbarHideMsDesc => "How long the scrollbar stays after the last scroll before it hides (500-10000). It stays while the pointer is on it.", "마지막 스크롤 뒤 스크롤바가 숨기까지의 시간(500~10000). 마우스를 올려 둔 동안에는 숨지 않습니다.";
    MenusCloseOnBlur => "Close open menus when another window takes focus", "다른 창으로 포커스가 가면 열린 메뉴 닫기";
    MenusCloseOnBlurDesc => "When the settings window loses focus, an open drop-down list closes. Off = it stays open until you click.", "설정 창이 포커스를 잃으면 열린 드롭다운 목록을 닫습니다. 끔 = 클릭할 때까지 유지.";
    SettingsNavWidth => "Width of the category list", "분류 목록의 폭";
    SettingsNavWidthDesc => "Width of the left side of this window, in pixels (140-600). Dragging the line between the two sides changes it.", "이 창 왼쪽의 폭(픽셀 · 140~600). 두 쪽 사이의 선을 끌어도 바뀝니다.";
    BlurGraceMs => "Unfocused transparency delay (ms)", "포커스 없을 때 투명도 적용 지연(ms)";
    BlurGraceMsDesc => "Grace period before the unfocused transparency applies when focus moves between this app's windows (0-2000). Prevents flicker; raise it on slow window managers.", "이 앱의 창들 사이에서 포커스가 옮겨 갈 때 포커스 없을 때 투명도가 적용되기까지의 유예(0~2000). 깜빡임을 막습니다 · 느린 창 관리자에서는 늘리세요.";
    // 글 = 형제 nsql-i18n `LblFlashShape` · `DescFlashShape` · `ValFlashShape*`(성능 향상 모드의 문장은 이 창에 없어 뺐다).
    FlashShape => "Flash message shape", "플래시 메시지 모양";
    FlashShapeDesc => "Background box of flash messages such as 'Copied': rectangle, rounded corners, or none (text only)", "'복사했습니다' 같은 플래시 메시지의 배경 상자: 직사각형 · 둥근 모서리 · 없음(글만)";
    FlashShapeRect => "Rectangle", "직사각형";
    FlashShapeRounded => "Rounded corners", "둥근 모서리";
    FlashShapeNone => "None", "없음";
    FlashFade => "Notice fade time", "알림이 사라지는 시간";
    FlashFadeDesc => "How long a notice takes to fade out, in milliseconds", "알림이 사라지는 데 걸리는 시간(ms)";
    OpenWindowDesc => "Starts this window hidden, with only its tray icon, when you log in", "로그인할 때 이 창을 숨긴 채(트레이 아이콘만) 띄웁니다";
    StartAgentDesc => "Starts 'nexa-link expose' for this folder when you log in", "로그인할 때 이 폴더로 'nexa-link expose'를 띄웁니다";
    ServiceTitle => "System service", "시스템 서비스";
    ServiceDesc => "Starts at boot, before anyone logs in. It is registered from the command line.", "부팅할 때 · 로그인 전부터 뜹니다. 등록은 명령줄에서 합니다.";
    RelayServer => "Relay server", "릴레이 서버";
    RelayServerDesc => "Where this device and its peers find each other. Sessions go directly between the PCs. A relay sees this device's ID and IP address and which device it looks for; it cannot read your sessions.", "이 기기와 상대가 서로를 찾는 곳입니다. 세션은 PC끼리 직접 오갑니다. 릴레이는 이 기기의 ID와 IP 주소, 찾는 기기를 보지만 세션 내용은 읽지 못합니다.";
    RelayNone => "None", "없음";
    RelayEnter => "Enter an address...", "직접 입력...";
    RelayUnread => "Could not read the tunnel's settings (nexa-link config).", "터널의 설정을 읽지 못했습니다(nexa-link config).";
    RelaySaved => "Saved.", "저장했습니다.";
    RelayNow => "The running agent uses: {}", "지금 떠 있는 에이전트가 쓰는 것: {}";
    RelayNowNone => "The running agent uses no relay.", "지금 떠 있는 에이전트는 릴레이를 쓰지 않습니다.";
    RelayToken => "A relay that asks for a token: set net.relay_token in settings.conf by hand (it is not shown or set here). Changing the address removes the token of the old one.", "토큰이 필요한 릴레이: settings.conf의 net.relay_token에 직접 적습니다(여기서는 보이지도 바꾸지도 않습니다). 주소를 바꾸면 옛 주소의 토큰은 지워집니다.";
    DefaultIs => "Default: {}", "기본값: {}";
    Reset => "Reset", "초기화";
    NumberRange => "Enter a number from {} to {}", "{}부터 {}까지의 숫자를 넣으세요";
    SwitchOn => "On", "켬";
    SwitchOff => "Off", "끔";
    CopiedKey => "Copied {}", "{} 복사했습니다";
    CopiedShown => "Copied the {} settings shown", "보이는 설정 {}개를 복사했습니다";
    SettingsOf => "{} - Settings", "{} - 설정";
    Reading => "reading...", "읽는 중...";
    OpenWindowAtLogin => "Open this window", "이 창 열기";
    StartAgentAtLogin => "Start the agent", "에이전트 시작";
    LoginNotChanged => "Not changed: {}", "바꾸지 못했습니다: {}";
    LoginLost => "A login item starts a program that is no longer there. Turn the switch off and on again.", "로그인 항목이 이제 없는 프로그램을 가리킵니다. 스위치를 껐다가 다시 켜세요.";
    LoginReplaced => "On. It replaced a different definition at {}", "켰습니다. {}에 있던 다른 정의를 덮어썼습니다";
    LoginRemovedOther => "Off. The definition it removed was not the one this window writes: {}", "껐습니다. 지운 정의는 이 창이 적는 것과 달랐습니다: {}";
    ServiceOn => "{}: registered", "{}: 등록됨";
    ServiceOff => "{}: not registered", "{}: 등록 안 됨";
    ServiceHowOn => "To register it, run as an administrator: {}", "등록하려면 관리자 권한으로 실행: {}";
    ServiceHowOff => "To remove it, run as an administrator: {}", "해제하려면 관리자 권한으로 실행: {}";
    RelayNotChanged => "Not changed: {}", "바꾸지 못했습니다: {}";
    RelayOn => "On. The public relay sees this device's ID and IP address and which device it looks for; it cannot read your sessions. The other PC must turn it on too.", "켰습니다. 공용 릴레이는 이 기기의 ID와 IP 주소, 찾는 상대를 봅니다(세션 내용은 읽을 수 없습니다). 상대 PC도 켜야 합니다.";
    RelayOff => "Off.", "껐습니다.";
    RelayRestart => "Stop the agent and start it again to apply.", "에이전트를 멈췄다가 다시 시작해야 적용됩니다.";
    LoginNoAgent => "cannot find the nexa-link program beside this window", "이 창 옆에서 nexa-link 프로그램을 찾지 못했습니다";
    // 에이전트에 닿지 못한 까닭.
    Unreadable => "the agent answered in a way this window cannot read: {}", "에이전트의 답을 이 창이 읽지 못했습니다: {}";
    NoAnswer => "no running 'nexa-link expose' answers for this folder", "이 폴더로 떠 있는 'nexa-link expose'가 없습니다";
    NotPermitted => "this user may not talk to that agent (the device-wide agent needs an administrator)", "이 사용자는 그 에이전트와 통신할 수 없습니다(기기 공용 에이전트는 관리자 권한이 필요합니다)";
    NoChannelOnOs => "the control channel is not available on this OS yet", "이 OS에서는 아직 제어 통로를 쓸 수 없습니다";
    PathTooLong => "the settings folder path is too long for the control channel; use a shorter --home", "설정 폴더 경로가 제어 통로에 쓰기에 너무 깁니다. 더 짧은 --home을 쓰세요";
    CouldNotReach => "could not reach the agent: {}", "에이전트에 닿지 못했습니다: {}";
    // 트레이.
    TrayAsking => "asking the agent...", "에이전트에 묻는 중...";
    TrayNotRunning => "the agent is not running", "에이전트가 꺼져 있습니다";
    TrayUnknown => "the agent's state is unknown", "에이전트의 상태를 알 수 없습니다";
    TrayRunning => "the agent is running", "에이전트가 실행 중입니다";
    TraySession => "a session is open", "세션이 열려 있습니다";
    TrayUdpHeld => "a UDP session is held", "UDP 세션이 막혀 있습니다";
    TraySeatLost => "another program with this identity took the relay seat", "같은 신원을 쓰는 다른 프로그램이 릴레이 자리를 가져갔습니다";
    TrayOpen => "Open window", "창 열기";
    TrayQuit => "Quit this window (the agent keeps running)", "이 창 끝내기(에이전트는 계속 실행됩니다)";
    // 설정을 파일로 내보내고 가져온다(설정 창의 왼쪽 아래).
    NoChangedSettings => "No settings differ from their defaults", "기본값과 다른 설정이 없습니다";
    ImportSettings => "Import…", "가져오기…";
    ExportSettings => "Export…", "내보내기…";
    Exported => "Exported {} settings to {}", "설정 {}개를 내보냈습니다: {}";
    Imported => "Imported {}: {} changed, {} skipped", "가져왔습니다 {}: {}개 바뀜 · {}개 건너뜀";
    ImportedSkipped => " (skipped: {})", " (건너뜀: {})";
    // 파일을 고르는 창의 글(형제 nexa-ui의 선택기가 받는다 — `{0}` · `{1}`은 선택기가 채운다).
    PkFileName => "File name:", "파일 이름:";
    PkFileType => "File type:", "파일 형식:";
    PkOkOpen => "Open", "열기";
    PkOkSave => "Save", "저장";
    PkOkFolder => "Select folder", "폴더 선택";
    PkFolderName => "Folder:", "폴더:";
    PkCancel => "Cancel", "취소";
    PkNewFolder => "New folder", "새 폴더";
    PkNewFolderName => "New folder", "새 폴더";
    PkShowHidden => "Show hidden files", "숨김 파일 표시";
    PkShowDot => "Show dot files", "점(.) 파일 표시";
    PkColName => "Name", "이름";
    PkColModified => "Date modified", "수정한 날짜";
    PkColSize => "Size", "크기";
    PkColKind => "Type", "종류";
    PkKindFolder => "Folder", "폴더";
    PkKindFile => "File", "파일";
    PkPlaceHome => "Home", "홈";
    PkPlaceDesktop => "Desktop", "바탕 화면";
    PkPlaceDocuments => "Documents", "문서";
    PkPlaceDownloads => "Downloads", "다운로드";
    PkPlaceDrives => "This PC", "내 PC";
    PkKindDrive => "Drive", "드라이브";
    PkPlaceRecent => "Recent", "최근";
    PkPathHint => "Type a path", "경로 입력";
    PkErrNotFound => "File not found", "파일이 없습니다";
    PkErrExists => "A file with this name exists — press again to overwrite", "같은 이름의 파일이 있습니다 — 한 번 더 누르면 덮어씁니다";
    PkOverwriteAsk => "\"{0}\" already exists. Replace it?", "\"{0}\" 파일이 이미 있습니다. 바꿀까요?";
    PkOverwriteYes => "Replace", "바꾸기";
    PkErrBadName => "This name is not allowed", "사용할 수 없는 이름입니다";
    PkErrList => "Cannot read this folder", "폴더를 읽을 수 없습니다";
    PkErrMkdir => "Cannot create the folder", "폴더를 만들 수 없습니다";
    PkMenuOpen => "Open", "열기";
    PkMenuCopyPath => "Copy path", "경로 복사";
    PkMenuCopyName => "Copy name", "이름 복사";
    PkMenuRefresh => "Refresh", "새로 고침";
    PkMenuRename => "Rename", "이름 바꾸기";
    PkErrRename => "Cannot rename", "이름을 바꿀 수 없습니다";
    PkMenuDelete => "Delete", "삭제";
    PkErrDelete => "Cannot delete", "삭제할 수 없습니다";
    PkPermDeleteAsk => "Permanently delete {0}? This cannot be undone.", "{0}을(를) 영구 삭제할까요? 되돌릴 수 없습니다.";
    PkMenuUndo => "Undo", "되돌리기";
    PkMenuRedo => "Redo", "다시 실행";
    PkErrUndo => "Cannot undo", "되돌릴 수 없습니다";
    PkMultiSelected => "{0} files selected ({1})", "파일 {0}개 선택({1})";
    PkFilterJson => "JSON settings (*.json)", "JSON 설정 (*.json)";
    PkFilterAll => "All files (*.*)", "모든 파일 (*.*)";
}

/// 나가는 연결의 상태를 지금 언어로(영어는 명령줄 `status`가 찍는 낱말과 같다).
pub(crate) fn link_word(state: nlink_core::control::LinkState) -> &'static str {
    use nlink_core::control::LinkState as S;
    t(match state {
        S::Connecting => Msg::LinkConnecting,
        S::Opening => Msg::LinkOpening,
        S::Direct => Msg::LinkDirect,
        S::Refused => Msg::LinkRefused,
        S::Unavailable => Msg::LinkUnavailable,
        S::Retrying => Msg::LinkRetrying,
        S::Stopped => Msg::LinkStopped,
    })
}

/// 릴레이와의 연결 상태를 지금 언어로.
pub(crate) fn relay_word(health: nlink_core::control::RelayHealth) -> &'static str {
    use nlink_core::control::RelayHealth as H;
    t(match health {
        H::Connecting => Msg::RelayConnecting,
        H::Connected => Msg::RelayConnected,
        H::Refused => Msg::RelayRefused,
        H::Failing => Msg::RelayFailing,
        H::Displaced => Msg::RelayDisplaced,
    })
}

/// 정해 둔 언어의 글(한국어가 비어 있으면 영어).
pub(crate) fn t(msg: Msg) -> &'static str {
    tr(current(), msg)
}

pub(crate) fn tr(lang: Lang, msg: Msg) -> &'static str {
    let row = msg.row();
    match lang {
        Lang::Ko if !row[1].is_empty() => row[1],
        _ => row[0],
    }
}

/// `{}` 자리에 인자를 차례로 넣은 글.
pub(crate) fn tf(msg: Msg, args: &[&dyn std::fmt::Display]) -> String {
    fill(t(msg), args)
}

fn fill(pattern: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::with_capacity(pattern.len() + 16);
    let mut parts = pattern.split("{}");
    let mut args = args.iter();
    if let Some(first) = parts.next() {
        out.push_str(first);
    }
    for part in parts {
        // 인자가 모자라면 자리를 그대로 둔다(시험이 자리 수를 맞춘다).
        match args.next() {
            Some(arg) => out.push_str(&arg.to_string()),
            None => out.push_str("{}"),
        }
        out.push_str(part);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_line_has_both_languages_with_the_same_number_of_slots() {
        for msg in Msg::ALL {
            let [en, ko] = msg.row();
            assert!(!en.is_empty() && !ko.is_empty(), "{msg:?}");
            assert_eq!(
                en.matches("{}").count(),
                ko.matches("{}").count(),
                "{msg:?}"
            );
            // 앞의 빈칸(줄 안의 자리 맞춤)도 같아야 한다.
            assert_eq!(
                en.len() - en.trim_start().len(),
                ko.len() - ko.trim_start().len(),
                "{msg:?}"
            );
        }
    }

    #[test]
    fn slots_are_filled_in_order_and_a_missing_one_is_left() {
        assert_eq!(fill("a {} b {}", &[&1, &"x"]), "a 1 b x");
        assert_eq!(fill("a {} b {}", &[&1]), "a 1 b {}");
        assert_eq!(fill("none", &[&1]), "none");
    }

    #[test]
    fn the_language_follows_the_setting_and_then_the_os() {
        assert_eq!(resolve(LangMode::System, Some("ko")), Lang::Ko);
        assert_eq!(resolve(LangMode::System, Some("ja")), Lang::En);
        assert_eq!(resolve(LangMode::System, None), Lang::En);
        assert_eq!(resolve(LangMode::En, Some("ko")), Lang::En);
        assert_eq!(resolve(LangMode::Ko, None), Lang::Ko);
        assert_eq!(tr(Lang::Ko, Msg::Stop), "중지");
        assert_eq!(tr(Lang::En, Msg::Stop), "Stop");
    }

    /// 영어의 상태 낱말은 명령줄이 찍는 것과 같다(`--dump`를 읽는 스크립트와 설명서가 같은 낱말을 본다).
    #[test]
    fn state_words_in_english_are_the_ones_the_command_line_prints() {
        use nlink_core::control::{LinkState as S, RelayHealth as H};
        for state in [
            S::Connecting,
            S::Opening,
            S::Direct,
            S::Refused,
            S::Unavailable,
            S::Retrying,
            S::Stopped,
        ] {
            assert_eq!(link_word(state), state.word());
        }
        for health in [
            H::Connecting,
            H::Connected,
            H::Refused,
            H::Failing,
            H::Displaced,
        ] {
            assert_eq!(relay_word(health), health.word());
        }
        assert_eq!(tr(Lang::Ko, Msg::LinkDirect), "직접 연결");
    }

    /// 시험은 언어를 바꾸지 않는다 — 전역이라 다른 시험(영어 글을 대조한다)이 흔들린다.
    #[test]
    fn nothing_but_the_window_sets_the_language() {
        for (name, source) in [
            ("model.rs", include_str!("model.rs")),
            ("view.rs", include_str!("view.rs")),
            ("tray.rs", include_str!("tray.rs")),
            ("main.rs", include_str!("main.rs")),
        ] {
            assert!(!source.contains("set_lang("), "{name} sets the language");
        }
    }
}
