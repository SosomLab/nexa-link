//! 설정 창의 내용 — 왼쪽에 검색란과 분류, 오른쪽에 항목 카드(형제 nexa-sql의 설정 창과 같은 짜임).
//!
//! 고른 것은 곧바로 반영되고 저장된다(적용 · 확인 버튼이 없다). 항목은 [`crate::registry`]의 표에서 나온다 —
//! 카드 · 검색 · 검증이 같은 표를 본다. 이 파일은 창을 모른다: 입력(`InputEvent`)을 받아 [`Outcome`]으로
//! "무엇을 바꾸라"를 돌려주고, 그리기 문맥에 그릴 뿐이다. 저장 · OS의 로그인 항목 · 터널의 설정
//! (`nexa-link config --set` — 창은 `settings.conf`를 직접 만지지 않는다 · DR-18)은 창(`window.rs`)이 한다.

use std::time::Instant;

use nexa_ctl::controls::button::Button;
use nexa_ctl::controls::combo::{Combo, ComboControl, ComboItem};
use nexa_ctl::controls::switch::Switch;
use nexa_ctl::controls::textbox::TextBox;
use nexa_ctl::controls::{
    card_pass, paint_note, CardPass, CardTone, Control, CopyBtn, Flash, FlashTone, PassTally,
    ScrollBars, SetCard, SetNote, SettingsBar, SplitAxis, SplitEvent, Splitter, TreeControl,
    TreeModel, TreeNode, TreeView,
};
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::event::InputEvent;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::widget::{Invalidations, Widget};

use crate::i18n::{t, tf, Lang, Msg};
use crate::prefs::Prefs;
use crate::registry::{self, Entry, Id, Kind, TREE};
use nlink_plat::login::Item;

/// 화면에서 고른 것 — 설정 키와 값(`Prefs::set`에 그대로 넘긴다).
pub(crate) type Change = (&'static str, String);

/// 공용 릴레이의 주소에서 보이는 부분. 실제 주소는 터널이 정한다(`nlink-agent`의 `PUBLIC_RELAY_URL` —
/// 창은 `net.public_relay=on`만 보낸다). 둘이 어긋나지 않게 시험이 그 파일을 대조한다.
pub(crate) const PUBLIC_RELAY_HOST: &str = "nlink.sosomlab.com";

/// 분류 목록(왼쪽)과 카드 목록(오른쪽) 사이의 경계 — 잡히는 띠의 폭 · 왼쪽의 최소 폭 · 오른쪽에 남길 최소 폭
/// (논리 px · 형제 nexa-sql `prefs_win.rs`의 `SPLIT_W` · `RIGHT_MIN`과 같다. 왼쪽 최소는 분류 이름이 짧아 더 좁다).
const SPLIT_W: f32 = 6.0;
const NAV_MIN: f32 = 140.0;
/// 왼쪽 폭의 상한 — `ui.settings_nav_width`가 받는 범위와 같아야 한다(넘는 값은 저장이 거절된다 · 시험이 본다).
const NAV_MAX: f32 = 600.0;
const RIGHT_MIN: f32 = 320.0;
/// 창 가장자리 · 구역 사이의 여백(논리 px).
const PAD: f32 = 12.0;
/// 아래 막대의 버튼 차례(`SettingsBar`에 준 글의 차례).
const BTN_EXPORT: usize = 0;
const BTN_IMPORT: usize = 1;
const BTN_JSON: usize = 2;
const BTN_CLOSE: usize = 3;

/// 릴레이 콤보의 값 — 공용 · 없음(그 밖의 값 = 직접 넣은 주소).
const RELAY_PUBLIC: &str = "public";
const RELAY_NONE: &str = "none";

/// 터널의 설정에서 읽은 릴레이 고르기.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RelayState {
    /// 공용 릴레이 스위치(`net.public_relay`)가 켜져 있는가.
    pub(crate) on: bool,
    /// 직접 정한 릴레이(`net.relay`) — 비어 있지 않으면 이것이 쓰인다.
    pub(crate) own: String,
}

/// 릴레이 콤보에서 고른 것.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum RelayPick {
    /// SosomLab 공용 릴레이.
    Public,
    /// 릴레이를 쓰지 않는다.
    None,
    /// 직접 넣은 주소(URL).
    Own(String),
}

impl RelayPick {
    /// 콤보의 값에서. 주소만 넣었으면 `https://`를 붙인다.
    fn of(value: &str) -> Self {
        match value.trim() {
            RELAY_PUBLIC => Self::Public,
            RELAY_NONE | "" => Self::None,
            own if own.contains("://") => Self::Own(own.to_owned()),
            own => Self::Own(format!("https://{own}")),
        }
    }
}

/// 설정 파일이 아닌 곳에서 읽은 값(일꾼 스레드가 읽어 온다).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Os {
    /// 에이전트 · 창의 로그인 항목(에이전트 쪽 `None` = 그 카드를 보이지 않는다 — 설치된 서비스를 보는 창).
    pub(crate) logins: (Option<bool>, bool),
    /// 로그인 항목이 이제 없는 프로그램을 가리킨다.
    pub(crate) login_lost: bool,
    /// 시스템 서비스가 등록돼 있는가(`None` = 알 수 없어 그 카드를 보이지 않는다).
    pub(crate) service: Option<bool>,
    /// 릴레이 고르기(`None` = 읽지 못했다 — 콤보를 잠근다).
    pub(crate) relay: Option<RelayState>,
}

/// OS의 지금 모습 — "System (English)"처럼 고를 것의 괄호에 적는다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Sys {
    pub(crate) lang: Lang,
    /// OS가 어두운가 — 모르면(테마를 직접 정한 채 떠서 OS 값을 본 적이 없으면) `None`이고 괄호를 뺀다.
    pub(crate) dark: Option<bool>,
}

/// 설정 창에서 일어난 일.
#[derive(Debug, Default)]
pub(crate) struct Outcome {
    /// 다시 그려야 하는가.
    pub(crate) redraw: bool,
    /// 고른 설정들(`ui.conf`).
    pub(crate) changes: Vec<Change>,
    /// 켜거나 끈 로그인 항목.
    pub(crate) logins: Vec<(Item, bool)>,
    /// 고른 릴레이.
    pub(crate) relay: Option<RelayPick>,
    /// 복사 버튼을 누른 키(창이 클립보드에 올린 뒤 [`SettingsView::copied`]를 부른다).
    pub(crate) copy: Option<&'static str>,
    /// Shift · ⌘/Ctrl을 누른 채 복사 버튼을 눌렀다 — 보이는 설정 전부를 적은 글(`copy`는 누른 카드의 키).
    pub(crate) copy_all: Option<String>,
    /// 내보내기 · 가져오기 버튼을 눌렀다(창이 파일을 고르게 한 뒤 [`SettingsView::set_status`]로 결과를 알린다).
    pub(crate) port: Option<Port>,
    /// Edit JSON 버튼을 눌렀다(창이 설정을 JSON으로 적어 OS의 프로그램으로 열고, 저장되면 들인다).
    pub(crate) edit_json: bool,
    /// Close 버튼을 눌렀다.
    pub(crate) close: bool,
}

/// 카드를 보일 것인가 — 판정은 형제 nexa-ui의 것이다(`nexa_ctl::controls::card_pass` · 세 앱이 같이 쓴다).
type Pass = CardPass;
/// 보일 자리가 아닌 카드(다른 분류 · 검색에 맞지 않음 · 이 OS의 것이 아님)도 "바뀌지 않아 숨은" 카드와 같이 둔다 —
/// 둘 다 보이지 않고 안내 줄에 세지 않는다.
const GONE: Pass = CardPass::HiddenUnchanged;

/// 왼쪽 나무 — 큰 분류 아래에 작은 분류(모두 펼친 채로 시작한다).
fn tree_model() -> TreeModel {
    let roots = TREE
        .iter()
        .map(|(group, cats)| {
            TreeNode::branch(
                t(group.label()),
                cats.iter()
                    .map(|cat| TreeNode::leaf(t(cat.label())))
                    .collect(),
            )
        })
        .collect();
    let mut model = TreeModel::new(roots);
    for at in 0..TREE.len() {
        model.set_expanded(&[at], true);
    }
    model
}

/// 설정을 파일로 옮기는 방향.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Port {
    Export,
    Import,
}

#[derive(Debug)]
enum Ctl {
    Combo(Box<Combo>),
    Text(Box<TextBox>),
    Switch(Switch),
    Info,
}

#[derive(Debug)]
struct Card {
    entry: &'static Entry,
    ctl: Ctl,
    reset: Button,
    copy: CopyBtn,
    /// 틀린 입력 · 저장 실패(빨강) — 있으면 알림 줄에 이것이 보인다.
    problem: Option<String>,
    /// 알릴 것(창이 넣는다 — 켜고 끈 결과 · 상태).
    note: Option<(String, CardTone)>,
    /// 값이 기본과 다르다(강조선 · Reset).
    changed: bool,
    /// 기본값을 보이는 글(`Default: …`의 뒤).
    default_shown: String,
}

#[derive(Debug)]
pub(crate) struct SettingsView {
    search: TextBox,
    query: String,
    /// 왼쪽 나무 · 고른 자리(큰 분류, 그 아래 작은 분류 — 없으면 큰 분류 전체) · 마지막으로 본 나무의 줄.
    tree: TreeView,
    sel: (usize, Option<usize>),
    tree_row: usize,
    /// 나무의 스크롤 막대가 보이는가(마지막으로 본 것).
    tree_bar: bool,
    cards: Vec<Card>,
    /// 위로 민 만큼(px) · 밀 수 있는 끝 · 카드 목록의 자리.
    scroll: i32,
    over: i32,
    list: Rect,
    /// 굴릴 때만 보이는 스크롤 막대(형제 nexa-ui의 `ScrollBars` — 굴리면 가늘게 · 올리면 굵게 · 잠시 뒤 숨는다)와
    /// 그것이 보는 자리(카드 목록 + 오른쪽 여백).
    bars: ScrollBars,
    vp: Rect,
    /// 분류 목록과 카드 목록 사이의 경계(끌어서 왼쪽 폭을 바꾼다) · 왼쪽 폭(논리 px · `ui.settings_nav_width`) ·
    /// 마지막으로 그린 배율과 왼쪽 폭의 상한(끌 때 쓴다).
    split: Splitter,
    nav_w: f32,
    nav_max: f32,
    scale: f32,
    /// 창이 포커스를 잃으면 열린 목록을 닫을 것인가(`ui.menus_close_on_blur`).
    close_on_blur: bool,
    /// 아래 막대(형제 nexa-dir3의 설정 창과 같은 짜임): 왼쪽에 스위치 둘(고급 항목 보기 · 기본값과 다른 것만
    /// 보기), 오른쪽에 버튼 넷. "변경"을 켜는 순간의 바뀐 키들을 붙잡아 둔다 — 값을 고치는 동안 카드가 사라지지
    /// 않게(`None` = 꺼짐).
    bar: SettingsBar,
    changed_keys: Option<Vec<&'static str>>,
    /// 카드 목록 위의 안내 한 줄(숨은 고급 항목의 수 · 바뀐 것이 없음)과 숨은 고급 항목의 수.
    note: Option<String>,
    adv_hidden: usize,
    /// 내보내기 · 가져오기 · JSON 편집의 결과를 알리는 줄(글 · 잘 됐는가 — 아래 막대의 위).
    status: Option<(String, bool)>,
    flash: Flash,
    flash_at: Rect,
    flash_ms: (u64, u64),
    flash_shape: crate::prefs::FlashShape,
    os: Option<Os>,
    /// 지금 떠 있는 에이전트가 쓰는 릴레이(`None` = 떠 있지 않다 · 모른다).
    live_relays: Option<Vec<String>>,
    /// 트레이 아이콘이 OS에 올라 있는가(Dock 카드의 알림에 쓴다).
    tray: bool,
    dock_icon: bool,
    /// macOS 전용 항목을 보일 것인가(시험이 바꾼다).
    macos: bool,
    /// 마지막으로 그린 카드 수와 내용의 높이(시험용 출력).
    drawn: (usize, i32),
}

/// "시스템"을 고른 창이 어두운가 — OS가 알려 주지 않으면(창이 뜨기 전 · 일부 Linux) 어둡게 그린다.
/// 창이 그리는 테마(`window.rs`의 `theme_for`)와 설정 창의 괄호 글이 이 한 곳을 본다.
pub(crate) fn system_is_dark(os_dark: Option<bool>) -> bool {
    os_dark.unwrap_or(true)
}

fn theme_name(dark: bool) -> &'static str {
    t(if dark { Msg::Dark } else { Msg::Light })
}

fn lang_name(lang: Lang) -> &'static str {
    t(match lang {
        Lang::En => Msg::LangEnglish,
        Lang::Ko => Msg::LangKorean,
    })
}

/// 고를 것의 이름(코드 → 화면의 글).
fn choice_label(entry: &Entry, code: &str, sys: Sys) -> String {
    match (entry.kind, code) {
        (Kind::Lang(_), "system") => tf(Msg::SystemChoice, &[&lang_name(sys.lang)]),
        (Kind::Lang(_), "ko") => lang_name(Lang::Ko).to_owned(),
        (Kind::Lang(_), _) => lang_name(Lang::En).to_owned(),
        (_, "auto") => t(Msg::ScrollbarAuto).to_owned(),
        (_, "always") => t(Msg::ScrollbarAlways).to_owned(),
        (_, "rect") => t(Msg::FlashShapeRect).to_owned(),
        (_, "rounded") => t(Msg::FlashShapeRounded).to_owned(),
        (_, "none") => t(Msg::FlashShapeNone).to_owned(),
        // 괄호에는 늘 실제로 적용되는 쪽을 적는다 — OS가 알려 주지 않아도(형제 nexa-sql · nexa-clip의 설정 창과 같다).
        (_, "system") => tf(Msg::SystemChoice, &[&theme_name(system_is_dark(sys.dark))]),
        (_, "dark") => theme_name(true).to_owned(),
        (_, "light") => theme_name(false).to_owned(),
        (_, other) => other.to_owned(),
    }
}

fn digits(c: char) -> bool {
    c.is_ascii_digit()
}

impl Card {
    fn new(entry: &'static Entry, prefs: &Prefs, sys: Sys) -> Self {
        let value = prefs.get(entry.key).unwrap_or_default();
        let (ctl, default_shown) = match entry.kind {
            Kind::Choice(codes) | Kind::Lang(codes) => {
                let items = codes
                    .iter()
                    .map(|code| ComboItem::new(*code, choice_label(entry, code, sys)))
                    .collect();
                let at = codes.iter().position(|c| *c == value).unwrap_or(0);
                (
                    Ctl::Combo(Box::new(Combo::new(items, at))),
                    choice_label(entry, entry.default, sys),
                )
            }
            Kind::Int { .. } => {
                let mut tb = TextBox::new("").with_text(&value);
                tb.set_char_filter(Some(digits));
                tb.set_max_chars(6);
                (Ctl::Text(Box::new(tb)), entry.default.to_owned())
            }
            Kind::Bool => (
                Ctl::Switch(Switch::new("", value == "on")),
                if entry.stored {
                    t(if entry.default == "on" {
                        Msg::SwitchOn
                    } else {
                        Msg::SwitchOff
                    })
                    .to_owned()
                } else {
                    String::new()
                },
            ),
            Kind::Relay => {
                let items = vec![
                    ComboItem::new(RELAY_PUBLIC, PUBLIC_RELAY_HOST),
                    ComboItem::new(RELAY_NONE, t(Msg::RelayNone)),
                ];
                let mut combo = Combo::new(items, 1);
                combo.set_custom_entry(t(Msg::RelayEnter), "");
                combo.set_custom_text(true);
                // 터널의 설정을 읽기 전에는 고르지 못한다(읽지 못한 값 위에 덮어쓰지 않게).
                combo.set_enabled(false);
                (Ctl::Combo(Box::new(combo)), String::new())
            }
            Kind::Info => (Ctl::Info, String::new()),
        };
        Self {
            entry,
            ctl,
            reset: Button::new(t(Msg::Reset)),
            copy: CopyBtn::new(),
            problem: None,
            note: None,
            changed: entry.stored && value != entry.default,
            default_shown,
        }
    }

    /// 컨트롤을 그 값으로 맞춘다(입력 중인 글 상자는 건드리지 않는다 — 치는 글이 바뀌지 않게).
    fn show(&mut self, value: &str) {
        match &mut self.ctl {
            Ctl::Combo(combo) => combo.select_value(value),
            Ctl::Text(tb) if !tb.is_focused() => tb.set_text(value),
            Ctl::Switch(sw) => sw.set_on(value == "on"),
            Ctl::Text(_) | Ctl::Info => {}
        }
    }

    fn ctl_bounds(&self) -> Rect {
        match &self.ctl {
            Ctl::Combo(c) => c.bounds(),
            Ctl::Text(t) => t.bounds(),
            Ctl::Switch(s) => s.bounds(),
            Ctl::Info => Rect::default(),
        }
    }

    /// 열려 있거나 직접 입력 중인 콤보인가 — 그동안에는 입력이 모두 그것으로 간다.
    fn modal(&self) -> bool {
        matches!(&self.ctl, Ctl::Combo(c) if c.is_open() || c.is_editing())
    }
}

impl SettingsView {
    pub(crate) fn new(prefs: &Prefs, sys: Sys) -> Self {
        let mut flash = Flash::new();
        flash.set_radius(6);
        let mut view = Self {
            search: TextBox::new(t(Msg::SearchSettings)).with_clearable(),
            query: String::new(),
            tree: TreeView::new(tree_model()),
            sel: (0, None),
            tree_row: 0,
            tree_bar: false,
            cards: registry::ENTRIES
                .iter()
                .map(|e| Card::new(e, prefs, sys))
                .collect(),
            scroll: 0,
            over: 0,
            list: Rect::default(),
            bars: ScrollBars::new(),
            vp: Rect::default(),
            split: Splitter::new(SplitAxis::Vertical),
            nav_w: NAV_MIN,
            nav_max: NAV_MIN,
            scale: 1.0,
            close_on_blur: true,
            bar: {
                let mut bar = SettingsBar::new(
                    t(Msg::AdvancedSwitch),
                    t(Msg::ChangedSwitch),
                    // 차례 = `BTN_*`.
                    &[
                        t(Msg::ExportSettings),
                        t(Msg::ImportSettings),
                        t(Msg::EditJson),
                        t(Msg::CloseSettings),
                    ],
                );
                bar.set_advanced(prefs.settings_advanced);
                bar
            },
            changed_keys: None,
            note: None,
            adv_hidden: 0,
            status: None,
            flash,
            flash_at: Rect::default(),
            flash_ms: (prefs.flash_hold_ms, prefs.flash_ms),
            flash_shape: prefs.flash_shape,
            os: None,
            live_relays: None,
            tray: false,
            dock_icon: prefs.dock_icon,
            macos: cfg!(target_os = "macos"),
            drawn: (0, 0),
        };
        view.sync(prefs);
        view
    }

    /// 글이 바뀌었다(언어 · OS의 밝게/어둡게) — 카드를 새 글로 다시 만든다. 검색어 · 분류 · 민 자리 · 읽어 둔
    /// 값 · 알림은 넘겨준다.
    pub(crate) fn rebuild(&mut self, prefs: &Prefs, sys: Sys) {
        let mut fresh = Self::new(prefs, sys);
        fresh.search = TextBox::new(t(Msg::SearchSettings))
            .with_clearable()
            .with_text(&self.query);
        fresh.query = std::mem::take(&mut self.query);
        // 나무는 새 글로 다시 만들어졌다 — 접어 둔 것과 고른 줄을 옮긴다.
        for (at, row) in self.tree.model().roots().iter().enumerate() {
            fresh.tree.model_mut().set_expanded(&[at], row.expanded);
        }
        fresh.tree.set_selected_row(self.tree.selected_row());
        fresh.sel = self.sel;
        fresh.tree_row = self.tree_row;
        fresh.scroll = self.scroll;
        fresh.over = self.over;
        // 끄는 중이거나 보이는 중인 막대 · 경계는 그대로 넘긴다(글만 바뀌었다).
        std::mem::swap(&mut fresh.bars, &mut self.bars);
        std::mem::swap(&mut fresh.split, &mut self.split);
        fresh.nav_w = self.nav_w;
        fresh.bar.set_changed(self.bar.changed());
        fresh.changed_keys = self.changed_keys.take();
        fresh.status = self.status.take();
        fresh.tray = self.tray;
        fresh.macos = self.macos;
        fresh.live_relays = self.live_relays.take();
        for (new, old) in fresh.cards.iter_mut().zip(&mut self.cards) {
            new.problem = old.problem.take();
            new.note = old.note.take();
        }
        if let Some(os) = self.os.take() {
            fresh.set_os(os);
        }
        *self = fresh;
    }

    /// 저장된 값을 컨트롤에 올린다(고른 뒤 · 밖에서 바뀐 뒤).
    pub(crate) fn sync(&mut self, prefs: &Prefs) {
        self.flash_ms = (prefs.flash_hold_ms, prefs.flash_ms);
        self.flash_shape = prefs.flash_shape;
        self.dock_icon = prefs.dock_icon;
        self.close_on_blur = prefs.menus_close_on_blur;
        self.bar.set_advanced(prefs.settings_advanced);
        // 끄는 중에는 저장된 값이 손의 자리를 되돌리지 않게 둔다.
        if !self.split.is_dragging() {
            #[allow(clippy::cast_precision_loss)]
            {
                self.nav_w = prefs.settings_nav_width as f32;
            }
        }
        for card in &mut self.cards {
            card.copy.set_feedback_ms(prefs.copy_ms);
            if !card.entry.stored {
                continue;
            }
            let Some(value) = prefs.get(card.entry.key) else {
                continue;
            };
            card.changed = value != card.entry.default;
            card.show(&value);
        }
    }

    /// 일꾼이 읽어 온 값을 올린다(로그인 항목 · 시스템 서비스 · 릴레이).
    pub(crate) fn set_os(&mut self, os: Os) {
        for card in &mut self.cards {
            match (card.entry.id, &mut card.ctl) {
                (Id::LoginWindow, Ctl::Switch(sw)) => sw.set_on(os.logins.1),
                (Id::LoginAgent, Ctl::Switch(sw)) => sw.set_on(os.logins.0.unwrap_or(false)),
                // 고르는 중인 콤보는 건드리지 않는다(다음 답이 맞춘다).
                (Id::Relay, Ctl::Combo(combo)) if !(combo.is_open() || combo.is_editing()) => {
                    combo.set_enabled(os.relay.is_some());
                    match &os.relay {
                        Some(relay) if !relay.own.is_empty() => combo.select_value(&relay.own),
                        Some(relay) if relay.on => combo.select_value(RELAY_PUBLIC),
                        Some(_) => combo.select_value(RELAY_NONE),
                        None => {}
                    }
                }
                _ => {}
            }
        }
        self.os = Some(os);
    }

    /// 떠 있는 에이전트가 쓰는 릴레이를 알린다. 달라졌으면 `true`.
    pub(crate) fn set_live_relays(&mut self, relays: Option<Vec<String>>) -> bool {
        let changed = self.live_relays != relays;
        self.live_relays = relays;
        changed
    }

    pub(crate) fn set_tray(&mut self, shown: bool) {
        self.tray = shown;
    }

    /// 카드에 알릴 것을 적는다(`None` = 지운다).
    pub(crate) fn set_note(&mut self, id: Id, note: Option<(String, CardTone)>) {
        if let Some(card) = self.cards.iter_mut().find(|c| c.entry.id == id) {
            card.note = note;
        }
    }

    /// 그 키의 카드에 저장하지 못한 까닭을 적는다(`None` = 지운다).
    pub(crate) fn set_problem(&mut self, key: &str, problem: Option<String>) {
        if let Some(card) = self
            .cards
            .iter_mut()
            .find(|c| !c.entry.key.is_empty() && c.entry.key == key)
        {
            card.problem = problem;
        }
    }

    /// 키를 클립보드에 올렸다 — 그 카드의 복사 버튼을 체크로 바꾸고 알림을 띄운다.
    pub(crate) fn copied(&mut self, key: &str, now: Instant) {
        let Some(card) = self
            .cards
            .iter_mut()
            .find(|c| !c.entry.key.is_empty() && c.entry.key == key)
        else {
            return;
        };
        // 앞서 복사하지 못했다는 글이 남아 있으면 지운다.
        card.problem = None;
        card.copy.press(now);
        self.flash_at = card.copy.rect();
        let (hold, fade) = self.flash_ms;
        self.flash
            .show(tf(Msg::CopiedKey, &[&key]), FlashTone::Ok, hold, fade);
    }

    /// 보이는 설정 전부를 클립보드에 올렸다 — 누른 카드의 버튼을 체크로 바꾸고 몇 개인지 알린다.
    pub(crate) fn copied_all(&mut self, key: &str, count: usize, now: Instant) {
        self.copied(key, now);
        if self.flash.active() {
            let (hold, fade) = self.flash_ms;
            self.flash
                .show(tf(Msg::CopiedShown, &[&count]), FlashTone::Ok, hold, fade);
        }
    }

    /// 보이는 설정(검색 · 분류 · 고급 · "변경"을 거친 것) 전부를 글로 — 카드마다 두 줄:
    /// `# 분류 > 이름`과 `키=값`. 형제 nexa-sql · nexa-dir3 `shown_as_text`와 같은 짜임이되, 이 창의 클립보드는
    /// ASCII만 받으므로(`nlink-plat`의 `clipboard` — Windows의 `clip.exe`가 그 밖의 글자를 깨뜨린다) 분류와 이름은
    /// 늘 영어로, 사이는 `›` 대신 `>`로 적는다. `ui.conf`에 적히는 설정만 싣는다(로그인 항목 · 릴레이는 빠진다).
    fn shown_as_text(&self) -> String {
        let mut out = String::new();
        for card in self.cards.iter().filter(|c| self.shows(c)) {
            let entry = card.entry;
            let value = match &card.ctl {
                _ if !entry.stored => continue,
                Ctl::Combo(combo) => combo.selected_value(),
                Ctl::Text(tb) => {
                    // 입력란의 글이 받을 수 없는 값이면 저장되지 않은 값이다 — 싣지 않는다
                    // (범위 밖 숫자 · ASCII가 아닌 글 하나 때문에 전체 복사가 거절되지 않게).
                    let text = tb.text().trim().to_owned();
                    if registry::check(entry.key, &text).is_err() {
                        continue;
                    }
                    text
                }
                Ctl::Switch(sw) => if sw.is_on() { "on" } else { "off" }.to_owned(),
                Ctl::Info => continue,
            };
            let en = |msg| crate::i18n::tr(Lang::En, msg);
            out.push_str(&format!(
                "# {} > {}\n{}={}\n",
                en(entry.cat.label()),
                en(entry.label),
                entry.key,
                value
            ));
        }
        out
    }

    /// 지금 보일 카드인가.
    fn shows(&self, card: &Card) -> bool {
        self.pass(card) == Pass::Show
    }

    /// 카드의 판정 — 검색어가 있으면 모든 분류에서 찾고, "변경"이 켜져 있으면 나무와 무관하게 바뀐 것 전부,
    /// 아니면 나무에서 고른 분류의 것(큰 분류를 고르면 그 아래 전부).
    fn pass(&self, card: &Card) -> Pass {
        let e = card.entry;
        if e.internal || (e.macos_only && !self.macos) {
            return GONE;
        }
        let known = match (e.id, &self.os) {
            (Id::LoginWindow, os) => os.is_some(),
            (Id::LoginAgent, os) => os.as_ref().is_some_and(|os| os.logins.0.is_some()),
            (Id::Service, os) => os.as_ref().is_some_and(|os| os.service.is_some()),
            _ => true,
        };
        let changed_on = self.changed_keys.is_some();
        let here = if !self.query.trim().is_empty() {
            registry::hit(e, &self.query)
        } else if changed_on {
            true
        } else {
            let (group, cat) = self.sel;
            TREE.get(group).is_some_and(|(_, cats)| match cat {
                Some(at) => cats.get(at) == Some(&e.cat),
                None => cats.contains(&e.cat),
            })
        };
        if !(known && here) {
            return GONE;
        }
        let in_set = self
            .changed_keys
            .as_ref()
            .is_some_and(|keys| keys.contains(&e.key));
        card_pass(changed_on, in_set, self.bar.advanced(), e.advanced)
    }

    /// 큰 분류의 줄을 고른다(그 아래 작은 분류의 카드가 모두 보인다).
    #[cfg(test)]
    fn pick(&mut self, group: registry::Group) {
        let at = TREE.iter().position(|(g, _)| *g == group).unwrap_or(0);
        let rows = self.tree.model().flatten();
        let row = rows.iter().position(|r| r.path == [at]).unwrap_or(0);
        self.tree.set_selected_row(row);
        self.tree_row = row;
        self.sel = (at, None);
        self.scroll = 0;
    }

    /// "변경" 보기를 켜고 끈다 — 켜는 순간의 바뀐 키들을 붙잡는다.
    fn set_changed_only(&mut self, on: bool) {
        self.bar.set_changed(on);
        self.changed_keys = on.then(|| {
            self.cards
                .iter()
                .filter(|c| c.changed)
                .map(|c| c.entry.key)
                .collect()
        });
        self.scroll = 0;
    }

    fn modal(&self) -> Option<usize> {
        self.cards.iter().position(Card::modal)
    }

    /// 글을 받는 글 상자(검색란 · 숫자 칸 · 릴레이 주소 칸) — 키 · 붙여넣기 · 조합 중인 글이 가는 곳.
    pub(crate) fn input_target(&mut self) -> Option<&mut TextBox> {
        if let Some(i) = self.modal() {
            return match &mut self.cards[i].ctl {
                Ctl::Combo(combo) => combo.editing_input(),
                _ => None,
            };
        }
        if self.search.is_focused() {
            return Some(&mut self.search);
        }
        self.cards.iter_mut().find_map(|c| match &mut c.ctl {
            Ctl::Text(tb) if tb.is_focused() => Some(&mut **tb),
            _ => None,
        })
    }

    /// Esc — 열린 콤보 · 입력 중인 주소 · 검색어가 있으면 그것부터 물린다. 물린 것이 없으면 `false`(창을 닫는다).
    pub(crate) fn escape(&mut self) -> bool {
        if let Some(i) = self.modal() {
            let mut inv = Invalidations::default();
            let esc = InputEvent::Key {
                key: nexa_ctl::event::Key::Escape,
                shift: false,
                primary: false,
            };
            if let Ctl::Combo(combo) = &mut self.cards[i].ctl {
                combo.set_focused(true);
                combo.on_event(&esc, &mut inv);
            }
            return true;
        }
        if !self.query.is_empty() {
            self.set_query("");
            self.search.set_text("");
            return true;
        }
        false
    }

    /// 열린 목록 · 입력 중인 칸을 물린다(창을 닫을 때 — 다시 열었을 때 남아 있지 않게). 검색어는 둔다.
    pub(crate) fn dismiss(&mut self) {
        if self.modal().is_some() {
            self.escape();
        }
        self.status = None;
    }

    /// 내보내기 · 가져오기의 결과를 맨 아래 줄에 알린다(`ok`가 아니면 빨갛게 · 다음 결과가 올 때까지 남는다).
    pub(crate) fn set_status(&mut self, text: String, ok: bool) {
        self.status = Some((text, ok));
    }

    fn set_query(&mut self, query: &str) {
        if self.query != query {
            query.clone_into(&mut self.query);
            self.scroll = 0;
        }
    }

    /// 휠 — 카드 목록을 민다(커서가 목록 위에 있을 때만 · 열린 콤보는 닫는다). 밀렸으면 `true`.
    pub(crate) fn wheel(&mut self, at: Point, dy: i32) -> bool {
        if self.tree.bounds().contains(at) && self.modal().is_none() {
            // 분류 나무 위에서는 나무가 굴림을 받는다(창이 낮아 분류가 다 보이지 않을 때).
            let before = self.tree.scroll();
            let mut inv = Invalidations::default();
            self.tree
                .on_event(&InputEvent::Wheel { delta: -dy * 3 }, &mut inv);
            self.note_tree_bar();
            return self.tree.scroll() != before || !inv.is_empty();
        }
        if !self.vp.contains(at) {
            return false;
        }
        let mut closed = false;
        if let Some(i) = self.modal() {
            let mut inv = Invalidations::default();
            if let Ctl::Combo(combo) = &mut self.cards[i].ctl {
                if combo.is_open() {
                    combo.close(&mut inv);
                    closed = true;
                }
            }
        }
        // 막대가 굴림을 받는다 — 밀고(휠 값은 px의 세 배로 받는다), 가늘게 드러난다.
        let to = self.feed_bars(&InputEvent::Wheel { delta: -dy * 3 }).0;
        let moved = to != self.scroll;
        self.scroll = to;
        moved || closed
    }

    /// 나무의 스크롤 막대가 보이는지 적어 둔다(`animating`이 숨을 때까지 시각을 받게 하려고).
    fn note_tree_bar(&mut self) {
        self.tree_bar = self.tree.bars_mut().is_visible();
    }

    /// 스크롤 막대에 입력을 넘긴다 — 새로 민 자리와, 막대가 그 입력을 가졌는가.
    fn feed_bars(&mut self, ev: &InputEvent) -> (i32, bool) {
        let (_, to, taken) = self.bars.on_event(
            ev,
            self.vp,
            self.vp.w,
            self.over.max(0) + self.vp.h,
            0,
            self.scroll,
            self.scale,
        );
        (to, taken)
    }

    /// 경계나 스크롤 막대를 끄는 중인가(끄는 동안에는 커서가 창을 나가도 손을 따라간다).
    pub(crate) fn dragging(&self) -> bool {
        self.split.is_dragging() || self.bars.is_dragging()
    }

    /// 경계 위에 커서가 있는가(끄는 중 포함) — 창이 커서 모양(↔)을 정한다.
    pub(crate) fn resizing(&self) -> bool {
        self.split.is_hover()
    }

    /// 커서가 창을 떠났다 · 창이 포커스를 잃었다 — 올려 둔 것(분류 · 복사 버튼 · 경계 · 막대의 굵은 모습)을 푼다.
    /// 바뀐 것이 있으면 `true`.
    pub(crate) fn pointer_gone(&mut self) -> bool {
        let mut moved = false;
        for card in &mut self.cards {
            moved |= card.copy.set_hover(false);
        }
        moved |= self.split.pointer_gone();
        // 막대는 창 밖의 자리를 받으면 굵은 모습을 푼다(끄는 중이면 그대로 따라온다).
        if !self.bars.is_dragging() {
            self.feed_bars(&InputEvent::MouseMove { x: -1, y: -1 });
        }
        moved
    }

    /// 설정 창이 포커스를 잃었다(형제 nexa-sql과 같다 — 비활성 = 마우스 상태 정리 · 열린 메뉴 닫기):
    /// 끌던 것(경계 · 막대)을 놓고, 올려 둔 것을 풀고, `ui.menus_close_on_blur`가 켜져 있으면 열린 목록을 닫는다.
    /// 글 상자의 포커스와 입력 중인 글은 그대로 둔다(돌아오면 이어서 친다). 끌던 경계를 놓았으면 그 폭이 나온다.
    pub(crate) fn window_blurred(&mut self) -> Outcome {
        let mut out = Outcome {
            redraw: true,
            ..Outcome::default()
        };
        let up = InputEvent::MouseUp { x: -1, y: -1 };
        if self.split.on_event(&up) == SplitEvent::End {
            out.changes
                .push((crate::prefs::KEY_SETTINGS_NAV_WIDTH, self.nav_text()));
        }
        if self.bars.is_dragging() {
            self.feed_bars(&up);
        }
        self.pointer_gone();
        if self.close_on_blur {
            let mut inv = Invalidations::default();
            for card in &mut self.cards {
                if let Ctl::Combo(combo) = &mut card.ctl {
                    if combo.is_open() {
                        combo.close(&mut inv);
                    }
                }
            }
        }
        out
    }

    /// 왼쪽 폭을 설정 파일에 적는 꼴(정수 논리 px).
    fn nav_text(&self) -> String {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let px = self.nav_w.round().max(0.0) as u64;
        px.to_string()
    }

    pub(crate) fn tick(&mut self, now: Instant) -> bool {
        let at = crate::view::clock_ms(now);
        let mut moved = self.search.tick(at);
        // 알림은 시각으로 끝낸다(그리지 않는 동안에도 끝나게).
        moved |= self.flash.active();
        let _ = self.flash.strength_at(now);
        // 막대는 시각으로 숨는다 · 경계는 올리면 서서히 진해진다.
        moved |= self.bars.tick(at);
        moved |= self.split.tick(at);
        moved |= self.tree.tick(at);
        self.note_tree_bar();
        moved |= self.bar.tick(at);
        for card in &mut self.cards {
            moved |= card.reset.tick(at);
            moved |= card.copy.next_tick(now).is_some();
            moved |= match &mut card.ctl {
                Ctl::Combo(c) => c.tick_hover(at),
                Ctl::Text(t) => t.tick(at),
                Ctl::Switch(_) | Ctl::Info => false,
            };
        }
        moved
    }

    pub(crate) fn animating(&self, now: Instant) -> bool {
        self.flash.active()
            // 보이는 막대는 숨을 때까지 시각을 받아야 한다("항상 표시"면 숨지 않으니 깨우지 않는다).
            || (self.bars.is_visible() && nexa_ctl::controls::scroll::hide_delay_ms() != 0)
            || self.bars.is_dragging()
            // 나무의 막대도 같다(나무는 막대를 내놓지 않아 받은 입력 · 시각 뒤에 적어 둔다).
            || (self.tree_bar && nexa_ctl::controls::scroll::hide_delay_ms() != 0)
            || self.split.is_animating()
            || self.bar.is_animating()
            || self.search.is_animating()
            || self.cards.iter().any(|c| {
                c.reset.is_animating()
                    || c.copy.next_tick(now).is_some()
                    || match &c.ctl {
                        Ctl::Combo(c) => c.hover_animating(),
                        Ctl::Text(t) => t.is_animating(),
                        Ctl::Switch(_) | Ctl::Info => false,
                    }
            })
    }

    /// 마지막으로 그린 카드 수와 내용의 높이.
    pub(crate) fn drawn(&self) -> (usize, i32) {
        self.drawn
    }

    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> Outcome {
        let mut out = Outcome::default();
        let mut inv = Invalidations::default();
        // 열린 콤보 · 입력 중인 주소가 있으면 입력은 모두 그것으로 간다(바깥을 누르면 닫히거나 확정된다).
        if let Some(i) = self.modal() {
            if let Ctl::Combo(combo) = &mut self.cards[i].ctl {
                combo.on_event(ev, &mut inv);
            }
            self.harvest(&mut out);
            out.redraw |= !inv.is_empty();
            return out;
        }
        let mouse = matches!(
            ev,
            InputEvent::MouseDown { .. }
                | InputEvent::MouseUp { .. }
                | InputEvent::MouseMove { .. }
        );
        if mouse {
            // 경계: 올리면 서서히 진해지고, 끌면 왼쪽 폭이 따라온다(놓을 때 저장한다). 끄는 동안 다른 것은 받지 않는다.
            match self.split.on_event(ev) {
                SplitEvent::None => {}
                SplitEvent::Hover => out.redraw = true,
                SplitEvent::Start => {
                    out.redraw = true;
                    return out;
                }
                SplitEvent::Drag(at) => {
                    #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
                    {
                        let px = |v: f32| (v * self.scale).round() as i32;
                        // 띠의 왼쪽 끝 → 왼쪽 폭(띠는 경계선의 가운데에 놓인다 — `paint`와 같은 셈).
                        let left = at + px(SPLIT_W) / 2 - 2 * px(PAD);
                        self.nav_w = (left as f32 / self.scale.max(0.1))
                            .clamp(NAV_MIN, self.nav_max.max(NAV_MIN));
                    }
                    out.redraw = true;
                    return out;
                }
                SplitEvent::End => {
                    out.changes
                        .push((crate::prefs::KEY_SETTINGS_NAV_WIDTH, self.nav_text()));
                    out.redraw = true;
                    return out;
                }
            }
            // 스크롤 막대: 보이는 막대를 누르면 끌린다(빈 자리는 그 자리로 옮긴다) · 올리면 굵어진다.
            let (to, taken) = self.feed_bars(ev);
            if to != self.scroll {
                self.scroll = to;
                out.redraw = true;
            }
            if taken {
                out.redraw = true;
                return out;
            }
        }
        match *ev {
            InputEvent::MouseDown {
                x,
                y,
                shift,
                primary,
            } => {
                let p = Point { x, y };
                // Shift · ⌘/Ctrl + 복사 버튼 = 보이는 설정 전부를 글로(형제 nexa-sql · nexa-dir3의 설정 창과 같다).
                let all = shift || primary;
                self.search.set_focused(self.search.bounds().contains(p));
                for card in &mut self.cards {
                    let over = card.ctl_bounds().contains(p);
                    match &mut card.ctl {
                        Ctl::Text(tb) => tb.set_focused(over),
                        Ctl::Combo(c) => c.set_focused(over),
                        Ctl::Switch(_) | Ctl::Info => {}
                    }
                    if card.copy.hit(p) && !card.entry.key.is_empty() {
                        out.copy = Some(card.entry.key);
                    }
                }
                if all && out.copy.is_some() {
                    // 실을 것이 없으면(릴레이처럼 `ui.conf` 밖의 카드만 보일 때) 키 하나만 복사한다.
                    out.copy_all = Some(self.shown_as_text()).filter(|text| !text.is_empty());
                }
                self.tree.set_focused(self.tree.bounds().contains(p));
                out.redraw = true;
            }
            InputEvent::MouseMove { x, y } => {
                let p = Point { x, y };
                for card in &mut self.cards {
                    let over = card.copy.hit(p);
                    out.redraw |= card.copy.set_hover(over);
                }
            }
            _ => {}
        }
        let keys = matches!(
            ev,
            InputEvent::Key { .. }
                | InputEvent::Char { .. }
                | InputEvent::SelectAll
                | InputEvent::Undo
                | InputEvent::Redo
        );
        // 키는 포커스를 가진 것에만, 마우스는 모두에게(자리가 없는 컨트롤은 받지 못한다).
        if !keys || self.search.is_focused() {
            self.search.on_event(ev, &mut inv);
        }
        // 나무: 누름은 그 위에서만, 움직임과 뗌은 늘(올려 둔 줄이 풀리게) · 키는 포커스가 있을 때.
        let on_tree = match *ev {
            InputEvent::MouseDown { x, y, .. } => self.tree.bounds().contains(Point { x, y }),
            _ if keys => self.tree.is_focused(),
            _ => true,
        };
        if on_tree {
            self.tree.on_event(ev, &mut inv);
            self.note_tree_bar();
        }
        let row = self.tree.selected_row();
        // 검색 중에는 카드가 분류와 무관한 전체다 — 이미 골라진 분류를 다시 눌러도 그 분류로 돌아간다.
        let again = !self.query.is_empty()
            && matches!(*ev, InputEvent::MouseDown { x, y, .. }
                if self.tree.row_hit(x, y).is_some_and(|(i, chevron)| i == row && !chevron));
        if row != self.tree_row || again {
            // 다른 줄을 골랐다 — 그 분류를 처음부터 보이고, 검색어는 지운다(검색 결과는 분류와 무관한 전체였다).
            self.tree_row = row;
            if let Some(path) = self.tree.model().flatten().get(row).map(|r| r.path.clone()) {
                self.sel = (path.first().copied().unwrap_or(0), path.get(1).copied());
            }
            self.scroll = 0;
            self.set_query("");
            self.search.set_text("");
            out.redraw = true;
        }
        // 아래 막대는 마우스만 받는다(키는 스스로 거른다).
        self.bar.on_event(ev, &mut inv);
        let shown: Vec<bool> = self.cards.iter().map(|c| self.shows(c)).collect();
        for (card, shown) in self.cards.iter_mut().zip(shown) {
            if !shown {
                continue;
            }
            match &mut card.ctl {
                // 잠긴 콤보(읽지 못한 릴레이)는 열리지 않는다.
                Ctl::Combo(c) if c.is_enabled() && (!keys || c.is_focused()) => {
                    c.on_event(ev, &mut inv);
                }
                Ctl::Text(tb) if !keys || tb.is_focused() => tb.on_event(ev, &mut inv),
                Ctl::Switch(sw) if !keys => sw.on_event(ev, &mut inv),
                _ => {}
            }
            if !keys && card.changed {
                card.reset.on_event(ev, &mut inv);
                // 누른 버튼에 포커스 테가 남지 않게.
                card.reset.set_focused(false);
            }
        }
        self.harvest(&mut out);
        out.redraw |= !inv.is_empty();
        out
    }

    /// 컨트롤들이 알린 것(바뀐 값 · 누름)을 모은다.
    fn harvest(&mut self, out: &mut Outcome) {
        if let Some(query) = self.search.take_changed() {
            self.set_query(&query);
            out.redraw = true;
        }
        if let Some(on) = self.bar.take_changed() {
            self.set_changed_only(on);
            out.redraw = true;
        }
        if let Some(on) = self.bar.take_advanced() {
            // 스위치의 자리는 설정에 남는다(다음에 열어도 그대로).
            out.changes.push((
                crate::prefs::KEY_SETTINGS_ADVANCED,
                if on { "on" } else { "off" }.to_owned(),
            ));
            self.scroll = 0;
            out.redraw = true;
        }
        match self.bar.take_clicked() {
            Some(BTN_EXPORT) => out.port = Some(Port::Export),
            Some(BTN_IMPORT) => out.port = Some(Port::Import),
            Some(BTN_JSON) => out.edit_json = true,
            Some(BTN_CLOSE) => out.close = true,
            _ => {}
        }
        for card in &mut self.cards {
            let entry = card.entry;
            let mut picked: Option<String> = None;
            match &mut card.ctl {
                Ctl::Combo(combo) => {
                    if let Some(value) = combo.take_changed() {
                        if entry.id == Id::Relay {
                            out.relay = Some(RelayPick::of(&value));
                            card.note = None;
                            card.problem = None;
                        } else {
                            picked = Some(value);
                        }
                    }
                }
                Ctl::Text(tb) => {
                    if let Some(text) = tb.take_changed() {
                        out.redraw = true;
                        if registry::check(entry.key, text.trim()).is_ok() {
                            picked = Some(text.trim().to_owned());
                        } else if let Kind::Int { min, max } = entry.kind {
                            // 틀린 값은 저장하지 않는다 — 받는 범위를 보인다.
                            card.problem = Some(tf(Msg::NumberRange, &[&min, &max]));
                        }
                    }
                    // Enter는 값을 바꾸지 않는다(이미 입력마다 저장했다).
                    let _ = tb.take_committed();
                }
                Ctl::Switch(sw) => {
                    if let Some(on) = sw.take_toggled() {
                        match entry.id {
                            Id::LoginWindow => out.logins.push((Item::Window, on)),
                            Id::LoginAgent => out.logins.push((Item::Agent, on)),
                            _ => picked = Some(if on { "on" } else { "off" }.to_owned()),
                        }
                        card.note = None;
                    }
                }
                Ctl::Info => {}
            }
            if card.reset.take_clicked() && entry.stored {
                picked = Some(entry.default.to_owned());
                // 입력 중이던 글 상자도 기본값으로 되돌린다.
                if let Ctl::Text(tb) = &mut card.ctl {
                    tb.set_focused(false);
                }
                card.show(entry.default);
            }
            if let Some(value) = picked {
                card.problem = None;
                card.changed = value != entry.default;
                out.changes.push((entry.key, value));
                out.redraw = true;
            }
        }
    }

    /// 카드의 알림 줄(문제가 먼저 · 다음이 창이 적은 것 · 그다음이 상태에서 나오는 것).
    fn note_of(&self, card: &Card) -> Option<(String, CardTone)> {
        if let Some(problem) = &card.problem {
            return Some((problem.clone(), CardTone::Bad));
        }
        let os = self.os.as_ref();
        match card.entry.id {
            Id::Relay => {
                let live = match &self.live_relays {
                    Some(list) if list.is_empty() => Some(t(Msg::RelayNowNone).to_owned()),
                    Some(list) => Some(tf(Msg::RelayNow, &[&list.join(", ")])),
                    None => None,
                };
                let unread = os.is_some_and(|os| os.relay.is_none());
                match (&card.note, live) {
                    (Some((note, tone)), Some(live)) => Some((format!("{note} {live}"), *tone)),
                    (Some(note), None) => Some(note.clone()),
                    (None, _) if unread => Some((t(Msg::RelayUnread).to_owned(), CardTone::Warn)),
                    (None, Some(live)) => Some((live, CardTone::Info)),
                    (None, None) if os.is_none() => {
                        Some((t(Msg::Reading).to_owned(), CardTone::Info))
                    }
                    (None, None) => None,
                }
            }
            Id::Service => {
                let registered = os.and_then(|os| os.service)?;
                Some((
                    service_lines(registered, cfg!(windows)).join(". "),
                    CardTone::Info,
                ))
            }
            Id::LoginWindow if card.note.is_none() && os.is_some_and(|os| os.login_lost) => {
                Some((t(Msg::LoginLost).to_owned(), CardTone::Warn))
            }
            Id::Dock if !self.dock_icon && !self.tray => {
                Some((t(Msg::DockNoTray).to_owned(), CardTone::Warn))
            }
            _ => card.note.clone(),
        }
    }

    /// 창 전체(`w`×`h`)에 그린다.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn paint(
        &mut self,
        dc: &mut dyn DrawCtx,
        theme: &Theme,
        (w, h): (i32, i32),
        scale: f32,
        now: Instant,
    ) {
        #[allow(clippy::cast_possible_truncation)]
        let px = |v: f32| (v * scale).round() as i32;
        let full = Rect::new(0, 0, w, h);
        let mut inv = Invalidations::default();
        dc.select_font(FontSlot::Base, false);
        dc.fill_rect(full, theme.window_bg);
        let text_h = dc.text_height();
        let pad = px(PAD);
        let field_h = text_h + px(12.0);
        let hidden = Rect::default();
        self.scale = scale;
        // 아래 막대(창 폭 전체): 왼쪽에 스위치 둘, 오른쪽에 같은 크기의 버튼 넷.
        let bar_h = SettingsBar::height(scale);
        let by = h - pad - bar_h;
        self.bar
            .place(dc, Rect::new(pad, by, (w - 2 * pad).max(0), bar_h), scale);
        self.bar.paint(dc, theme);
        dc.select_font(FontSlot::Base, false);
        // 결과 줄: 아래 막대의 바로 위(있을 때만 자리를 잡는다).
        let mut bottom = by - pad;
        if let Some((text, ok)) = &self.status {
            let row = Rect::new(pad, bottom - text_h, (w - 2 * pad).max(1), text_h);
            let color = if *ok { theme.text_dim } else { theme.danger };
            dc.push_clip(row);
            dc.text(row.x, row.y, row, text, color);
            dc.pop_clip();
            bottom = row.y - px(8.0);
        }
        // 왼쪽 폭: 끌어서 정한 값을, 오른쪽에 카드가 들어갈 자리를 남기는 데까지만.
        #[allow(clippy::cast_precision_loss)]
        {
            self.nav_max =
                ((w - 4 * pad) as f32 / scale.max(0.1) - RIGHT_MIN).clamp(NAV_MIN, NAV_MAX);
        }
        let left_w = px(self.nav_w.clamp(NAV_MIN, self.nav_max));

        // 왼쪽: 검색란과 나무꼴 분류.
        self.search.set_scale(scale);
        self.search
            .set_bounds(Rect::new(pad, pad, left_w, field_h), &mut inv);
        self.search.paint(dc, theme);
        let searching = !self.query.trim().is_empty();
        let tree_top = pad + field_h + px(8.0);
        self.tree.set_scale(scale);
        self.tree.set_bounds(
            Rect::new(pad, tree_top, left_w, (bottom - tree_top).max(0)),
            &mut inv,
        );
        self.tree.paint(dc, theme);
        dc.select_font(FontSlot::Base, false);
        let split = pad + left_w + pad;
        // 경계: 가는 선 + 올리거나 끌 때 진해지는 손잡이(잡히는 띠는 선의 양쪽으로 조금 넓다).
        let band = px(SPLIT_W);
        self.split.set_rect(Rect::new(
            split - band / 2,
            pad,
            band,
            (bottom - pad).max(0),
        ));
        self.split.paint(dc, theme);

        // 오른쪽 맨 위: 안내 한 줄(숨은 고급 항목의 수 · 바뀐 것이 없음) — 있을 때만 자리를 잡는다.
        let passes: Vec<Pass> = self.cards.iter().map(|c| self.pass(c)).collect();
        let tally = PassTally::of(passes.iter().copied());
        self.adv_hidden = tally.hidden_advanced;
        self.note = match tally.note(self.changed_keys.is_some()) {
            SetNote::NothingChanged => Some(t(Msg::NoChangedSettings).to_owned()),
            SetNote::AdvancedHidden(n) => Some(tf(Msg::AdvancedHidden, &[&n])),
            SetNote::None => None,
        };
        let mut list_top = pad;
        if let Some(note) = &self.note {
            let row = Rect::new(split + pad, pad, (w - split - 2 * pad).max(1), text_h);
            list_top += paint_note(dc, theme, row, text_h, scale, note);
        }
        // 카드 목록(목록 밖으로 나간 부분은 잘린다 · 컨트롤은 온전히 들어온 것만 놓는다).
        let bar_w = px(6.0);
        let list = Rect::new(
            split + pad,
            list_top,
            (w - split - 2 * pad - bar_w).max(1),
            (bottom - list_top).max(1),
        );
        self.list = list;
        // 막대가 보는 자리 = 목록 + 오른쪽에 남긴 여백(가는 막대는 그 여백에, 굵은 막대는 카드 끝에 조금 겹친다).
        self.vp = Rect::new(list.x, list.y, list.w + bar_w, list.h);
        let gap = px(8.0);
        let key_room = text_h + px(10.0);
        let shown: Vec<bool> = passes.iter().map(|p| *p == Pass::Show).collect();
        // 큰 분류 전체 · 검색 결과 · "변경" 보기에서는 카드가 어느 분류의 것인지 제목에 적는다.
        let with_cat = searching || self.sel.1.is_none() || self.changed_keys.is_some();
        let notes: Vec<Option<(String, CardTone)>> =
            self.cards.iter().map(|c| self.note_of(c)).collect();
        let relay_desc = format!("{} {}", t(Msg::RelayServerDesc), t(Msg::RelayToken));
        let mut top = list.y - self.scroll;
        let mut count = 0;
        let mut open: Option<usize> = None;
        dc.push_clip(list);
        for (i, card) in self.cards.iter_mut().enumerate() {
            if !shown[i] {
                // 보이지 않는 카드의 컨트롤은 자리가 없어 누를 수 없다.
                place_ctl(&mut card.ctl, hidden, scale, &mut inv);
                card.reset.set_bounds(hidden, &mut inv);
                card.copy.set_rect(hidden);
                continue;
            }
            count += 1;
            let entry = card.entry;
            let title = if with_cat {
                format!("{} \u{203a} {}", t(entry.cat.label()), t(entry.label))
            } else {
                t(entry.label).to_owned()
            };
            let tail = if card.default_shown.is_empty() {
                String::new()
            } else {
                tf(Msg::DefaultIs, &[&card.default_shown])
            };
            // 컨트롤의 폭과, `Default: …`를 어디에 적을지: 컨트롤과 같은 줄의 오른쪽 끝(형제 nexa-dir3와 같다) —
            // 그 줄에 들어갈 자리가 없을 때만 아래 줄로 내린다.
            let want_w = match (&card.ctl, entry.id) {
                (Ctl::Combo(_), Id::Relay) => px(320.0),
                (Ctl::Combo(_), _) => px(220.0),
                (Ctl::Text(_), _) => px(110.0),
                (Ctl::Switch(sw), _) => sw.wanted_width(dc).max(px(44.0)),
                (Ctl::Info, _) => 0,
            };
            let reset_w = dc.text_width(card.reset.label()) + px(24.0);
            let tail_w = dc.text_width(&tail);
            let tail_beside = !tail.is_empty()
                && !matches!(card.ctl, Ctl::Info)
                && want_w + px(10.0) + reset_w + px(16.0) + tail_w <= list.w - px(40.0);
            let frame = SetCard {
                title: &title,
                key: entry.key,
                desc: if entry.id == Id::Relay {
                    &relay_desc
                } else {
                    t(entry.desc)
                },
                note: notes[i].as_ref().map(|(s, tone)| (s.as_str(), *tone)),
                tail: if tail_beside { "" } else { &tail },
                control_h: if matches!(card.ctl, Ctl::Info) {
                    0
                } else {
                    field_h
                },
                key_room,
                changed: card.changed,
                dimmed: false,
            };
            let height = frame.measure(dc, list.w, scale);
            if top + height <= list.y || top >= list.bottom() {
                // 목록 밖 — 그리지 않는다.
                place_ctl(&mut card.ctl, hidden, scale, &mut inv);
                card.reset.set_bounds(hidden, &mut inv);
                card.copy.set_rect(hidden);
                top += height + gap;
                continue;
            }
            let place = frame.paint(dc, theme, (list.x, top), list.w, scale, list);
            top += height + gap;
            let inside = |r: Rect| r.y >= list.y && r.bottom() <= list.bottom();
            // 키 옆의 복사 버튼.
            let copy_at = Rect::new(
                place.key.right() + px(4.0),
                place.key.y - px(2.0),
                key_room - px(4.0),
                place.key.h,
            );
            if place.key.w > 0 && inside(copy_at) {
                card.copy.set_rect(copy_at);
                card.copy.paint(dc, theme, 1.0, scale, now);
            } else {
                card.copy.set_rect(hidden);
            }
            // 컨트롤과 Reset.
            let width = want_w.min(place.control.w);
            let at = Rect::new(place.control.x, place.control.y, width, place.control.h);
            if place.control.h > 0 && inside(at) {
                place_ctl(&mut card.ctl, at, scale, &mut inv);
                if card.modal() {
                    // 열린 목록은 맨 마지막에 그린다(다른 카드가 덮지 않게).
                    open = Some(i);
                } else {
                    paint_ctl(&card.ctl, dc, theme);
                }
                let reset_at = Rect::new(at.right() + px(10.0), at.y, reset_w, at.h);
                if card.changed && entry.stored && reset_at.right() <= place.control.right() {
                    card.reset.set_scale(scale);
                    card.reset.set_bounds(reset_at, &mut inv);
                    card.reset.paint(dc, theme);
                } else {
                    card.reset.set_bounds(hidden, &mut inv);
                }
                if tail_beside {
                    dc.select_font(FontSlot::Base, false);
                    dc.text(
                        place.control.right() - tail_w,
                        at.y + (at.h - text_h) / 2,
                        place.control,
                        &tail,
                        theme.text_dim,
                    );
                }
            } else {
                place_ctl(&mut card.ctl, hidden, scale, &mut inv);
                card.reset.set_bounds(hidden, &mut inv);
            }
            dc.select_font(FontSlot::Base, false);
        }
        dc.pop_clip();
        let content = top + self.scroll - list.y - gap;
        self.drawn = (count, content.max(0));
        // 넘친 만큼만 밀 수 있다. 창이 커져 민 것이 끝을 넘었으면 다음 그림에서 맞는다(`wheel`이 자른다).
        self.over = (content - list.h).max(0);
        self.scroll = self.scroll.min(self.over);
        if count == 0 {
            let none = if searching {
                tf(Msg::NoSettingMatches, &[&self.query.trim()])
            } else if self.note.is_some() {
                // 위의 안내 줄이 까닭을 말한다(바뀐 것이 없음 · 고급 항목만 있는 분류).
                String::new()
            } else {
                t(Msg::Reading).to_owned()
            };
            dc.text(list.x, list.y + px(6.0), list, &none, theme.text_dim);
        }
        // "항상 표시"(`ui.scrollbars=always`)면 넘칠 때 굴리지 않아도 보인다.
        if self.over > 0
            && nexa_ctl::controls::scroll::hide_delay_ms() == 0
            && !self.bars.is_visible()
        {
            self.bars.show();
        }
        self.bars.paint(
            dc,
            theme,
            self.vp,
            self.vp.w,
            self.over + self.vp.h,
            0,
            self.scroll,
            scale,
        );
        dc.select_font(FontSlot::Base, false);
        if let Some(i) = open {
            paint_ctl(&self.cards[i].ctl, dc, theme);
            dc.select_font(FontSlot::Base, false);
        }
        // 알림은 맨 마지막에. 누른 버튼이 이번에 그려지지 않았으면 띄우지 않는다.
        if self.flash.active() {
            self.flash_shape
                .apply(&mut self.flash, px(5.0), theme.is_dark);
            let still = self.cards.iter().any(|c| c.copy.rect() == self.flash_at);
            if self.flash_at.w > 0 && still {
                self.flash.paint(dc, theme, self.flash_at, full);
                dc.select_font(FontSlot::Base, false);
            } else {
                self.flash.clear();
            }
        }
    }
}

fn place_ctl(ctl: &mut Ctl, at: Rect, scale: f32, inv: &mut Invalidations) {
    match ctl {
        Ctl::Combo(c) => {
            c.set_scale(scale);
            c.set_bounds(at, inv);
        }
        Ctl::Text(t) => {
            t.set_scale(scale);
            t.set_bounds(at, inv);
        }
        Ctl::Switch(s) => {
            s.set_scale(scale);
            s.set_bounds(at, inv);
        }
        Ctl::Info => {}
    }
}

fn paint_ctl(ctl: &Ctl, dc: &mut dyn DrawCtx, theme: &Theme) {
    match ctl {
        Ctl::Combo(c) => c.paint(dc, theme),
        Ctl::Text(t) => t.paint(dc, theme),
        Ctl::Switch(s) => s.paint(dc, theme),
        Ctl::Info => {}
    }
}

/// 시스템 서비스 카드의 두 글 — 지금 상태와, 바꾸려면 칠 명령(관리자 권한이 필요해 창이 대신 하지 않는다).
/// `registered` = 등록돼 있는가 · `windows` = Windows인가(다른 OS에서는 `sudo`를 앞에 붙인다).
fn service_lines(registered: bool, windows: bool) -> [String; 2] {
    let label = t(Msg::ServiceTitle);
    let command = |flag: &str| {
        let lead = if windows { "" } else { "sudo " };
        format!("{lead}nexa-link autostart --system {flag}")
    };
    if registered {
        [
            tf(Msg::ServiceOn, &[&label]),
            tf(Msg::ServiceHowOff, &[&command("--disable")]),
        ]
    } else {
        [
            tf(Msg::ServiceOff, &[&label]),
            tf(Msg::ServiceHowOn, &[&command("--enable")]),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Group;
    use nexa_ctl::controls::RecordCtx;
    use nexa_ctl::event::Key;

    const SYS: Sys = Sys {
        lang: Lang::En,
        dark: Some(false),
    };

    fn view() -> SettingsView {
        // 알림은 짧게(시험이 끝나기를 기다린다).
        let mut prefs = Prefs::default();
        prefs.set("ui.flash_hold_ms", "200").expect("hold");
        prefs.set("ui.flash_ms", "200").expect("fade");
        let mut view = SettingsView::new(&prefs, SYS);
        view.sync(&Prefs::default());
        view.flash_ms = (200, 200);
        view.macos = true;
        // 시험은 고급 항목까지 본다(숨기는 것은 그것을 보는 시험이 따로 끈다).
        view.bar.set_advanced(true);
        view
    }

    /// 나무에서 그 글의 줄을 누른다(줄의 자리는 나무가 안다 — 위에서부터 눌러 본다).
    fn click_tree(view: &mut SettingsView, label: &str) -> Outcome {
        let area = view.tree.bounds();
        let mut y = area.y + 4;
        while y < area.bottom() {
            let out = view.on_event(&down(area.x + area.w / 2, y));
            view.on_event(&InputEvent::MouseUp {
                x: area.x + area.w / 2,
                y,
            });
            if view.tree.selected_label().as_deref() == Some(label) {
                return out;
            }
            y += 8;
        }
        panic!("no row '{label}' in the tree");
    }

    /// 아래 막대의 `i`번째 버튼의 자리.
    fn button(view: &SettingsView, i: usize) -> Rect {
        view.bar.button_bounds(i).expect("a button of the bar")
    }

    fn draw(view: &mut SettingsView) -> RecordCtx {
        let mut dc = RecordCtx::with_surface(820, 620);
        view.paint(&mut dc, &Theme::light(), (820, 620), 1.0, Instant::now());
        dc
    }

    /// 긴 창에 그린다(한 분류의 카드가 모두 들어온다).
    fn draw_tall(view: &mut SettingsView) -> RecordCtx {
        let mut dc = RecordCtx::with_surface(820, 2400);
        view.paint(&mut dc, &Theme::light(), (820, 2400), 1.0, Instant::now());
        dc
    }

    fn says(dc: &RecordCtx, what: &str) -> bool {
        dc.texts.iter().any(|(_, _, _, s)| s.contains(what))
    }

    fn down(x: i32, y: i32) -> InputEvent {
        InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        }
    }

    /// 사각형의 가운데를 누르고 뗀다.
    fn click(view: &mut SettingsView, r: Rect) -> Outcome {
        let (x, y) = (r.x + r.w / 2, r.y + r.h / 2);
        let mut out = view.on_event(&down(x, y));
        let up = view.on_event(&InputEvent::MouseUp { x, y });
        out.changes.extend(up.changes);
        out.logins.extend(up.logins);
        out.relay = out.relay.or(up.relay);
        out.port = out.port.or(up.port);
        out.edit_json |= up.edit_json;
        if up.copy_all.is_some() {
            out.copy_all = up.copy_all;
        }
        out.close |= up.close;
        out.redraw |= up.redraw;
        out
    }

    fn card(view: &SettingsView, id: Id) -> &Card {
        view.cards.iter().find(|c| c.entry.id == id).expect("card")
    }

    fn type_text(view: &mut SettingsView, text: &str) -> Outcome {
        let mut out = Outcome::default();
        for c in text.chars() {
            let got = view.on_event(&InputEvent::Char { c, now_ms: 0 });
            out.changes.extend(got.changes);
            out.redraw |= got.redraw;
        }
        out
    }

    fn key(key: Key) -> InputEvent {
        InputEvent::Key {
            key,
            shift: false,
            primary: false,
        }
    }

    #[test]
    fn the_service_lines_say_the_state_and_the_command_that_changes_it() {
        let [state, how] = service_lines(false, false);
        assert!(state.ends_with("not registered"), "{state}");
        assert!(
            how.ends_with("sudo nexa-link autostart --system --enable"),
            "{how}"
        );
        let [state, how] = service_lines(true, true);
        assert!(state.ends_with(": registered"), "{state}");
        assert!(
            how.ends_with(": nexa-link autostart --system --disable"),
            "{how}"
        );
    }

    #[test]
    fn the_bottom_bar_has_two_switches_and_four_buttons_that_ask_the_window() {
        let mut view = view();
        let dc = draw(&mut view);
        for label in [
            "Advanced",
            "Changed",
            "Export\u{2026}",
            "Import\u{2026}",
            "Edit JSON\u{2026}",
            "Close",
        ] {
            assert!(says(&dc, label), "{label}");
        }
        // 한 줄에: 스위치 둘이 왼쪽, 같은 크기의 버튼 넷이 오른쪽 끝에 붙어 차례로.
        let buttons = [
            button(&view, BTN_EXPORT),
            button(&view, BTN_IMPORT),
            button(&view, BTN_JSON),
            button(&view, BTN_CLOSE),
        ];
        let row = buttons[0].y;
        assert!(buttons.iter().all(|b| b.y == row && b.w == 96 && b.h == 28));
        assert!(buttons.windows(2).all(|p| p[1].x == p[0].right() + 8));
        assert_eq!(buttons[3].right(), 820 - 12);
        assert_eq!(buttons[3].bottom(), 620 - 12);
        let (advanced, changed) = (view.bar.advanced_bounds(), view.bar.changed_bounds());
        assert!(advanced.y == row && changed.y == row && advanced.x == 12);
        assert!(advanced.right() < changed.x && changed.right() < buttons[0].x);
        // 나무 · 카드 목록은 막대의 위에서 끝난다.
        assert!(view.tree.bounds().bottom() <= row && view.list.bottom() <= row);

        assert_eq!(click(&mut view, buttons[0]).port, Some(Port::Export));
        assert_eq!(click(&mut view, buttons[1]).port, Some(Port::Import));
        let out = click(&mut view, buttons[2]);
        assert!(out.edit_json && !out.close && out.port.is_none());
        let out = click(&mut view, buttons[3]);
        assert!(out.close && !out.edit_json);
        // 다른 곳을 누르면 아무것도 청하지 않는다.
        let search = view.search.bounds();
        let out = click(&mut view, search);
        assert!(out.port.is_none() && !out.edit_json && !out.close);

        // 결과는 막대의 바로 위 줄에 — 다음 결과가 오면 바뀌고, 창을 닫으면 지워진다.
        view.set_status("Exported 14 settings to /x/y.json".to_owned(), true);
        let dc = draw(&mut view);
        let y = dc
            .texts
            .iter()
            .find(|(_, _, _, s)| s.contains("Exported 14 settings"))
            .map(|(_, y, _, _)| *y)
            .expect("status");
        // 그 줄만큼 나무와 목록이 올라간다. 막대는 그대로다.
        assert!(y < row && view.list.bottom() < y && view.tree.bounds().bottom() < y);
        assert_eq!(button(&view, BTN_EXPORT), buttons[0]);
        view.set_status("/x/y.json: not a settings file".to_owned(), false);
        let dc = draw(&mut view);
        assert!(says(&dc, "not a settings file") && !says(&dc, "Exported 14"));
        view.dismiss();
        assert!(!says(&draw(&mut view), "not a settings file"));

        // 스위치와 겹칠 만큼 좁으면 겹치는 버튼은 놓지 않는다 — 놓이지 않은 버튼은 누를 수 없다.
        let mut dc = RecordCtx::with_surface(520, 400);
        view.paint(&mut dc, &Theme::light(), (520, 400), 1.0, Instant::now());
        assert_eq!(button(&view, BTN_EXPORT), Rect::default());
        assert!(button(&view, BTN_CLOSE).w > 0);
    }

    /// 검색 중에 이미 골라진 분류를 다시 눌러도 그 분류로 돌아간다(검색어가 지워진다).
    #[test]
    fn pressing_the_selected_category_again_leaves_the_search() {
        let mut view = view();
        draw(&mut view);
        click_tree(&mut view, "Language");
        draw(&mut view);
        view.set_query("time");
        view.search.set_text("time");
        assert!(!says(&draw_tall(&mut view), "ui.lang"), "search results");
        let out = click_tree(&mut view, "Language");
        assert!(out.redraw && view.query.is_empty() && view.search.text().is_empty());
        assert_eq!(view.sel, (0, Some(1)));
        assert!(says(&draw(&mut view), "ui.lang"));
    }

    /// 낮은 창에서는 나무도 굴러가고(커서가 나무 위일 때), 드러난 막대가 숨을 때까지 시각을 받는다.
    #[test]
    fn the_tree_scrolls_under_the_wheel_and_asks_for_ticks_until_its_bar_hides() {
        let mut view = view();
        let mut dc = RecordCtx::with_surface(820, 200);
        view.paint(&mut dc, &Theme::light(), (820, 200), 1.0, Instant::now());
        let area = view.tree.bounds();
        let over = Point {
            x: area.x + area.w / 2,
            y: area.y + area.h / 2,
        };
        let cards = view.scroll;
        assert!(!view.animating(Instant::now()));
        assert!(view.wheel(over, 40), "the tree took the wheel");
        assert!(view.tree.scroll().1 > 0);
        assert_eq!(view.scroll, cards, "the cards did not move");
        assert!(view.tree_bar && view.animating(Instant::now()));
    }

    #[test]
    fn the_tree_shows_a_group_or_one_of_its_categories_and_folds() {
        let mut view = view();
        let dc = draw(&mut view);
        // 큰 분류와 그 아래 작은 분류가 모두 펼쳐져 있다.
        for label in [
            "General",
            "Appearance",
            "Behavior",
            "Confirmation",
            "Startup",
            "At login",
            "Network",
            "Relay",
        ] {
            assert!(says(&dc, label), "{label}");
        }
        // 처음에는 첫 큰 분류 — 그 아래 작은 분류의 카드가 모두, 제목에 분류가 붙어 나온다.
        assert_eq!(view.sel, (0, None));
        assert!(says(&dc, "Appearance \u{203a} Theme"));
        assert!(says(&draw_tall(&mut view), "Language \u{203a} Language"));
        // 작은 분류를 누르면 그것만(제목에 분류가 붙지 않는다).
        click_tree(&mut view, "Language");
        let dc = draw(&mut view);
        assert_eq!(view.sel, (0, Some(1)));
        assert_eq!(view.drawn().0, 1);
        assert!(says(&dc, "ui.lang") && !says(&dc, "ui.theme") && !says(&dc, "\u{203a}"));
        click_tree(&mut view, "Scrolling & menus");
        let dc = draw(&mut view);
        assert!(says(&dc, "ui.scrollbars") && says(&dc, "ui.menus_close_on_blur"));
        assert!(!says(&dc, "ui.confirm_ms"));
        // 큰 분류를 접으면 그 아래 줄이 사라지고, 펼치면 돌아온다(다른 큰 분류는 그대로).
        let rows = |view: &SettingsView| view.tree.model().flatten().len();
        let all = rows(&view);
        view.tree.model_mut().toggle(&[1]);
        assert_eq!(rows(&view), all - 3);
        let dc = draw(&mut view);
        assert!(!says(&dc, "Confirmation") && says(&dc, "Appearance"));
        // 접힌 채로도 나머지 줄은 제 분류를 고른다.
        click_tree(&mut view, "Relay");
        assert_eq!(view.sel, (3, Some(0)));
        assert!(says(&draw(&mut view), "Relay server"));
        view.tree.model_mut().toggle(&[1]);
        assert_eq!(rows(&view), all);
        // 글이 바뀌어 다시 만들어도 고른 줄과 접어 둔 것은 그대로다.
        view.tree.model_mut().toggle(&[0]);
        let row = view.tree.selected_row();
        view.rebuild(&Prefs::default(), SYS);
        assert_eq!(rows(&view), all - 2);
        assert_eq!((view.tree.selected_row(), view.sel), (row, (3, Some(0))));
    }

    #[test]
    fn advanced_settings_hide_until_the_switch_is_on_and_a_line_counts_them() {
        // 판정(형제 nexa-dir3 `card_pass`): 조건마다 결과를 혼자 바꾸는 쌍.
        assert_eq!(card_pass(false, false, false, true), Pass::HiddenAdvanced);
        assert_eq!(card_pass(false, false, true, true), Pass::Show);
        assert_eq!(card_pass(false, false, false, false), Pass::Show);
        assert_eq!(card_pass(true, false, true, false), GONE);
        assert_eq!(card_pass(true, true, false, true), Pass::Show);

        let mut view = view();
        view.sync(&Prefs::default());
        let dc = draw_tall(&mut view);
        // General: 고급 셋(설정 창이 주 창을 활성으로 · 유예 시간 · 분류 목록의 폭)이 숨고, 맨 위 줄이 그 수를 말한다.
        assert_eq!(view.adv_hidden, 3);
        assert!(says(
            &dc,
            "3 advanced setting(s) hidden \u{2014} turn on Advanced"
        ));
        assert!(says(&dc, "ui.theme") && !says(&dc, "ui.blur_grace_ms"));
        let note_y = dc
            .texts
            .iter()
            .find(|(_, _, _, s)| s.contains("advanced setting(s) hidden"))
            .map(|(_, y, _, _)| *y)
            .expect("note");
        assert!(note_y < view.list.y, "the line sits above the cards");
        // 검색도 같다 — 맞은 고급 항목은 숨고 수로만 나온다.
        view.set_query("time");
        draw_tall(&mut view);
        let shown = view.drawn().0;
        assert!(view.adv_hidden >= 2, "flash times");
        view.set_query("");
        // 스위치를 켜면 설정에 남기라고 알리고, 저장된 값이 돌아오면 모두 보인다(안내 줄은 사라진다).
        let switch = view.bar.advanced_bounds();
        let out = click(&mut view, switch);
        assert_eq!(out.changes, [("ui.settings_advanced", "on".to_owned())]);
        let mut prefs = Prefs::default();
        prefs.set("ui.settings_advanced", "on").expect("set");
        view.sync(&prefs);
        let dc = draw_tall(&mut view);
        assert_eq!(view.adv_hidden, 0);
        assert!(says(&dc, "ui.blur_grace_ms") && !says(&dc, "advanced setting(s) hidden"));
        view.set_query("time");
        draw_tall(&mut view);
        assert!(view.drawn().0 > shown);
        // 스위치 자신의 설정은 카드가 없고 검색에도 나오지 않는다.
        view.set_query("settings_advanced");
        draw_tall(&mut view);
        assert_eq!(view.drawn().0, 0);
    }

    #[test]
    fn the_default_is_written_at_the_right_end_of_the_control_row() {
        let mut view = view();
        let dc = draw(&mut view);
        let at = |dc: &RecordCtx, what: &str| {
            dc.texts
                .iter()
                .find(|(_, _, _, s)| s.as_str() == what)
                .map(|(x, y, _, _)| (*x, *y))
        };
        let control = card(&view, Id::Theme).ctl_bounds();
        let (x, y) = at(&dc, "Default: System (Light)").expect("default");
        // 컨트롤과 같은 줄(세로로 그 안) · 컨트롤의 오른쪽 · 카드의 오른쪽 끝 가까이.
        assert!(y >= control.y && y < control.bottom(), "{y} in {control:?}");
        assert!(x > control.right());
        assert!(x > view.list.x + view.list.w / 2);
        // 값이 바뀌어 Reset이 놓여도 그 오른쪽이다.
        let mut prefs = Prefs::default();
        prefs.set("ui.theme", "dark").expect("theme");
        view.sync(&prefs);
        let dc = draw(&mut view);
        let reset = card(&view, Id::Theme).reset.bounds();
        let (x, _) = at(&dc, "Default: System (Light)").expect("default");
        assert!(reset.w > 0 && x > reset.right());
        // 들어갈 자리가 없는 좁은 창에서는 아래 줄로 내려간다(겹치지 않는다).
        let mut dc = RecordCtx::with_surface(560, 620);
        view.paint(&mut dc, &Theme::light(), (560, 620), 1.0, Instant::now());
        let control = card(&view, Id::Theme).ctl_bounds();
        if let Some((_, y)) = at(&dc, "Default: System (Light)") {
            assert!(
                y >= control.bottom() || control.w == 0,
                "{y} vs {control:?}"
            );
        }
    }

    #[test]
    fn changed_shows_what_differed_when_it_was_turned_on_in_every_category() {
        let mut view = view();
        draw(&mut view);
        let before = view.drawn().0;
        let switch = view.bar.changed_bounds();
        let out = click(&mut view, switch);
        assert!(out.redraw && out.changes.is_empty());
        // 모두 기본값이면 보일 카드가 없다 — 위의 줄이 그렇다고 말한다.
        let dc = draw(&mut view);
        assert_eq!(view.drawn().0, 0);
        assert!(says(&dc, "No settings differ from their defaults"));
        click(&mut view, switch);
        // 둘을 바꾼 뒤 켜면 그 둘만 — 나무에서 고른 분류와 무관하고, 고급 항목이어도(스위치가 꺼져 있어도) 나온다.
        let mut prefs = Prefs::default();
        prefs.set("ui.theme", "dark").expect("theme");
        prefs.set("ui.flash_ms", "900").expect("flash");
        view.sync(&prefs);
        draw(&mut view);
        click(&mut view, switch);
        let dc = draw(&mut view);
        assert_eq!(view.drawn().0, 2);
        assert!(says(&dc, "ui.theme") && says(&dc, "ui.flash_ms") && !says(&dc, "ui.lang"));
        assert!(
            says(&dc, "Copy & notices \u{203a}"),
            "the category is in the title"
        );
        // 켠 채로 값을 기본으로 되돌려도 카드는 남는다(고치는 동안 사라지지 않는다).
        prefs.set("ui.theme", "system").expect("theme");
        view.sync(&prefs);
        draw(&mut view);
        assert_eq!(view.drawn().0, 2);
        // 언어가 바뀌어 카드를 다시 만들어도 그대로다.
        view.rebuild(&prefs, SYS);
        draw(&mut view);
        assert_eq!(view.drawn().0, 2);
        // 끄면 고른 분류로 돌아간다.
        let switch = view.bar.changed_bounds();
        click(&mut view, switch);
        view.bar.set_advanced(true);
        draw(&mut view);
        assert_eq!(view.drawn().0, before);
    }

    #[test]
    fn a_category_shows_its_cards_and_the_first_choices_name_what_the_os_has() {
        let mut view = view();
        let dc = draw_tall(&mut view);
        // General: 언어 · 테마 · Dock · 창 투명도 넷 · 스크롤바 둘 · 메뉴 닫기 · 분류 목록의 폭. 다른 분류의 카드는 없다.
        for what in [
            "Language",
            "Theme",
            "Show Dock icon",
            "ui.lang",
            "ui.theme",
            "ui.transparency",
            "ui.transparency_blur",
        ] {
            assert!(says(&dc, what), "{what}");
        }
        assert!(!says(&dc, "Relay server") && !says(&dc, "ui.confirm_ms"));
        assert!(says(&dc, "ui.close_to_tray"));
        assert_eq!(view.drawn().0, 9);
        // 콤보의 얼굴 = OS의 지금 값을 괄호에.
        assert!(says(&dc, "System (English)") && says(&dc, "System (Light)"));
        assert!(says(&dc, "Default: System (Light)"));
        // 기본값이라 Reset이 없다.
        assert!(!says(&dc, "Reset"));
        // macOS 밖에서는 Dock 카드가 없다.
        view.macos = false;
        assert!(!says(&draw_tall(&mut view), "Show Dock icon"));
        // 어두운 OS · 한국어 OS면 괄호의 글이 따라간다.
        let mut other = SettingsView::new(
            &Prefs::default(),
            Sys {
                lang: Lang::Ko,
                dark: Some(true),
            },
        );
        let dc = draw_tall(&mut other);
        // 언어의 이름은 그 언어 자신의 말이다(영어 화면에서도 "한국어").
        assert!(says(&dc, "System (한국어)") && says(&dc, "System (Dark)"));
        assert!(!says(&dc, "Korean"));
        // OS가 밝은지 어두운지 알려 주지 않아도 괄호에는 실제로 그려지는 쪽이 적힌다(모르면 어둡게 그린다).
        let mut unknown = SettingsView::new(
            &Prefs::default(),
            Sys {
                lang: Lang::En,
                dark: None,
            },
        );
        let dc = draw_tall(&mut unknown);
        assert!(says(&dc, "System (Dark)") && system_is_dark(None));
        assert!(!dc.texts.iter().any(|(_, _, _, s)| s == "System"));
        assert!(!system_is_dark(Some(false)) && system_is_dark(Some(true)));
        // 테마의 한국어 이름은 형제와 같다.
        assert_eq!(crate::i18n::tr(Lang::Ko, Msg::Light), "라이트");
        assert_eq!(crate::i18n::tr(Lang::Ko, Msg::Dark), "다크");
        assert_eq!(crate::i18n::tr(Lang::En, Msg::LangKorean), "한국어");
    }

    #[test]
    fn picking_from_a_combo_is_a_change_and_reset_goes_back_to_the_default() {
        let mut view = view();
        draw(&mut view);
        let theme = card(&view, Id::Theme).ctl_bounds();
        assert!(theme.w > 0);
        // 콤보를 연다 → 입력은 그것으로만 간다 → 아래 화살표 두 번 + Enter = 셋째 항목(dark).
        assert!(click(&mut view, theme).changes.is_empty());
        assert!(view.modal().is_some());
        view.on_event(&key(Key::Down));
        view.on_event(&key(Key::Down));
        let out = view.on_event(&key(Key::Enter));
        assert_eq!(out.changes, [("ui.theme", "dark".to_owned())]);
        assert!(view.modal().is_none());
        // 저장된 값이 올라오면 기본과 다르다 — Reset이 보인다.
        let mut prefs = Prefs::default();
        prefs.set("ui.theme", "dark").expect("dark");
        view.sync(&prefs);
        let dc = draw(&mut view);
        assert!(says(&dc, "Reset") && says(&dc, "Dark"));
        let reset = card(&view, Id::Theme).reset.bounds();
        assert!(reset.w > 0);
        let out = click(&mut view, reset);
        assert_eq!(out.changes, [("ui.theme", "system".to_owned())]);
        assert!(!says(&draw(&mut view), "Reset"));
    }

    #[test]
    fn a_number_is_saved_as_it_is_typed_only_while_it_is_in_range() {
        let mut view = view();
        view.pick(Group::Behavior);
        draw(&mut view);
        let field = card(&view, Id::ConfirmMs).ctl_bounds();
        view.on_event(&down(field.x + field.w - 4, field.y + field.h / 2));
        view.on_event(&InputEvent::MouseUp {
            x: field.x + field.w - 4,
            y: field.y + field.h / 2,
        });
        assert!(view.input_target().is_some(), "the field took the focus");
        view.on_event(&key(Key::End));
        // 3000 뒤에 0을 치면 30000(범위 안) → 저장. 하나 더 치면 300000(범위 밖) → 저장하지 않고 범위를 보인다.
        let out = type_text(&mut view, "0");
        assert_eq!(out.changes, [("ui.confirm_ms", "30000".to_owned())]);
        let out = type_text(&mut view, "0");
        assert!(out.changes.is_empty());
        let dc = draw(&mut view);
        assert!(says(&dc, "Enter a number from 1000 to 30000"));
        // 저장된 값이 올라와도 치고 있는 글은 바뀌지 않는다.
        let mut prefs = Prefs::default();
        prefs.set("ui.confirm_ms", "30000").expect("set");
        view.sync(&prefs);
        assert_eq!(
            view.input_target().map(|tb| tb.display_text()),
            Some("300000".to_owned())
        );
        // 지우면 다시 맞는 값 → 저장되고 알림이 사라진다.
        let out = type_text(&mut view, "\u{8}");
        assert_eq!(out.changes, [("ui.confirm_ms", "30000".to_owned())]);
        assert!(!says(&draw(&mut view), "Enter a number"));
    }

    #[test]
    fn search_reads_every_category_and_a_category_click_clears_it() {
        let mut view = view();
        draw(&mut view);
        let search = view.search.bounds();
        view.on_event(&down(search.x + 20, search.y + search.h / 2));
        view.on_event(&InputEvent::MouseUp {
            x: search.x + 20,
            y: search.y + search.h / 2,
        });
        type_text(&mut view, "time");
        let dc = draw(&mut view);
        // 결과는 분류와 무관한 전체이고 제목에 분류가 붙는다.
        assert!(says(&dc, "Copy & notices \u{203a} Notice time"));
        assert!(says(&dc, "ui.confirm_ms") && !says(&dc, "ui.theme"));
        // 낱말은 모두 맞아야 한다.
        type_text(&mut view, " out");
        draw(&mut view);
        assert_eq!(view.drawn().0, 1, "only ui.flash_ms");
        // 0건.
        type_text(&mut view, " zzz");
        let dc = draw(&mut view);
        assert!(says(&dc, "No setting matches 'time out zzz'"));
        // 분류를 누르면 검색어가 지워지고 그 분류가 보인다.
        click_tree(&mut view, "Network");
        assert!(view.query.is_empty() && view.search.display_text().is_empty());
        assert!(says(&draw(&mut view), "Relay server"));
        // Esc: 검색어가 있으면 그것부터 지우고, 없으면 물릴 것이 없다(창을 닫는다).
        view.set_query("x");
        assert!(view.escape() && view.query.is_empty());
        assert!(!view.escape());
    }

    #[test]
    fn startup_cards_wait_for_what_the_os_says_and_switches_ask_for_login_items() {
        let mut view = view();
        view.pick(Group::Startup);
        // 읽어 오기 전에는 카드가 없다(틀린 상태를 보이지 않는다).
        let dc = draw(&mut view);
        assert!(view.drawn().0 == 0 && says(&dc, "reading..."));
        view.set_os(Os {
            logins: (Some(false), true),
            login_lost: true,
            service: Some(false),
            relay: None,
        });
        let dc = draw(&mut view);
        assert_eq!(view.drawn().0, 3);
        assert!(says(&dc, "Open this window") && says(&dc, "Start the agent"));
        assert!(says(&dc, "not registered"));
        assert!(says(&dc, "no longer"), "the lost login item is told");
        let agent = card(&view, Id::LoginAgent).ctl_bounds();
        let out = click(&mut view, agent);
        assert_eq!(out.logins, [(Item::Agent, true)]);
        assert!(out.changes.is_empty(), "not a ui.conf key");
        // 설치된 서비스를 보는 창에서는 에이전트 스위치가 없다.
        view.set_os(Os {
            logins: (None, true),
            ..Os::default()
        });
        draw(&mut view);
        assert_eq!(view.drawn().0, 1, "no agent switch, no service card");
    }

    #[test]
    fn the_relay_combo_shows_what_the_tunnel_has_and_a_pick_names_what_to_set() {
        assert_eq!(RelayPick::of("public"), RelayPick::Public);
        assert_eq!(RelayPick::of("none"), RelayPick::None);
        assert_eq!(
            RelayPick::of("relay.example"),
            RelayPick::Own("https://relay.example".to_owned())
        );
        assert_eq!(
            RelayPick::of(" http://127.0.0.1:3340 "),
            RelayPick::Own("http://127.0.0.1:3340".to_owned())
        );
        let mut view = view();
        view.pick(Group::Network);
        // 읽기 전: 잠겨 있다.
        let dc = draw(&mut view);
        assert!(says(&dc, "Relay server") && says(&dc, "net.relay"));
        assert!(
            says(&dc, "net.relay_token"),
            "the token is for the command line"
        );
        let combo = card(&view, Id::Relay).ctl_bounds();
        click(&mut view, combo);
        assert!(view.modal().is_none(), "locked until the value is read");
        // 공용이 켜져 있다 → 얼굴 = 공용 주소.
        view.set_os(Os {
            relay: Some(RelayState {
                on: true,
                own: String::new(),
            }),
            ..Os::default()
        });
        assert!(says(&draw(&mut view), PUBLIC_RELAY_HOST));
        // 직접 정한 릴레이가 있으면 그것이 얼굴이다.
        view.set_os(Os {
            relay: Some(RelayState {
                on: true,
                own: "https://relay.example".to_owned(),
            }),
            ..Os::default()
        });
        assert!(says(&draw(&mut view), "https://relay.example"));
        // 목록에서 고른다: 열고 → Enter = 가리키고 있던 항목(알림 줄이 바뀌어 컨트롤의 자리가 옮겨졌다).
        let combo = card(&view, Id::Relay).ctl_bounds();
        click(&mut view, combo);
        assert!(view.modal().is_some());
        let out = view.on_event(&key(Key::Enter));
        assert!(
            matches!(out.relay, Some(RelayPick::Public | RelayPick::None)),
            "{:?}",
            out.relay
        );
        assert!(out.changes.is_empty(), "the tunnel's setting, not ui.conf");
        // 떠 있는 에이전트가 쓰는 것과 결과 알림이 카드에 적힌다.
        assert!(view.set_live_relays(Some(vec!["https://relay.example/".to_owned()])));
        view.set_note(Id::Relay, Some(("Saved.".to_owned(), CardTone::Ok)));
        let dc = draw(&mut view);
        assert!(says(&dc, "Saved.") && says(&dc, "running agent uses"));
        // 읽지 못했으면 잠기고 그 사실을 적는다.
        view.set_note(Id::Relay, None);
        view.set_live_relays(None);
        view.set_os(Os::default());
        assert!(says(&draw(&mut view), "Could not read the tunnel's"));
    }

    /// 공용 릴레이의 보이는 주소는 터널이 실제로 쓰는 주소와 같아야 한다.
    #[test]
    fn the_public_relay_host_is_the_one_the_tunnel_uses() {
        let agent = include_str!("../../nlink-agent/src/settings.rs");
        assert!(agent.contains(&format!(
            "PUBLIC_RELAY_URL: &str = \"https://{PUBLIC_RELAY_HOST}\""
        )));
    }

    /// Shift · ⌘/Ctrl과 함께 복사 버튼을 누르면 보이는 설정 전부가 글로 나온다(카드마다 `# 분류 > 이름`과 `키=값`).
    #[test]
    fn a_copy_button_pressed_with_shift_or_the_command_key_copies_every_setting_shown() {
        let mut view = view();
        draw(&mut view);
        click_tree(&mut view, "Language");
        draw(&mut view);
        let copy = card(&view, Id::Lang).copy.rect();
        let press = |view: &mut SettingsView, shift: bool, primary: bool| {
            view.on_event(&InputEvent::MouseDown {
                x: copy.x + 2,
                y: copy.y + 2,
                shift,
                primary,
            })
        };
        // 그냥 누르면 키 하나.
        let out = press(&mut view, false, false);
        assert!(out.copy == Some("ui.lang") && out.copy_all.is_none());
        for (shift, primary) in [(true, false), (false, true)] {
            let out = press(&mut view, shift, primary);
            assert_eq!(out.copy, Some("ui.lang"));
            assert_eq!(
                out.copy_all.as_deref(),
                Some("# Language > Language\nui.lang=system\n")
            );
        }
        // 큰 분류에서는 그 아래 보이는 것 전부 — 고급을 끄면 고급 항목은 빠지고, `ui.conf`의 것이 아닌 카드도 빠진다.
        view.pick(Group::General);
        view.bar.set_advanced(false);
        draw_tall(&mut view);
        let all = view.shown_as_text();
        assert!(
            all.starts_with("# Appearance > Theme\nui.theme=system\n"),
            "{all}"
        );
        assert!(all.contains("\n# Language > Language\nui.lang=system\n"));
        assert!(!all.contains("ui.blur_grace_ms") && !all.contains("ui.settings_advanced"));
        assert_eq!(all.lines().count() % 2, 0);
        view.pick(Group::Startup);
        assert_eq!(view.shown_as_text(), "", "login items are not in ui.conf");
        // 입력란에 받을 수 없는 값이 적혀 있으면(저장되지 않은 값) 그 줄은 싣지 않는다.
        view.pick(Group::Behavior);
        draw_tall(&mut view);
        assert!(view.shown_as_text().contains("\nui.confirm_ms="));
        for card in &mut view.cards {
            if let ("ui.confirm_ms", Ctl::Text(tb)) = (card.entry.key, &mut card.ctl) {
                tb.set_text("한글");
            }
        }
        let all = view.shown_as_text();
        assert!(all.is_ascii() && !all.contains("ui.confirm_ms"), "{all}");
        // 실을 것이 없는 분류에서 Shift+복사 = 키 하나만(빈 글로 클립보드가 거절하지 않게).
        view.pick(Group::Network);
        draw_tall(&mut view);
        assert_eq!(view.shown_as_text(), "");
        // 한국어 화면에서도 글은 ASCII다(클립보드가 그것만 받는다) · 알림은 몇 개인지 알린다.
        assert!(all.is_ascii());
        view.pick(Group::General);
        draw(&mut view);
        view.copied_all("ui.theme", 4, Instant::now());
        assert!(says(&draw(&mut view), "Copied the 4 settings shown"));
        // 창은 그 글을 여러 줄을 받는 길로 올린다.
        let window = include_str!("window.rs").replace("\r\n", "\n");
        assert!(window.contains("nlink_plat::clipboard::set_lines(text)"));
        assert!(
            window.contains("self.mods.super_key()") && window.contains("self.mods.control_key()")
        );
    }

    #[test]
    fn a_copied_key_shows_a_check_and_a_notice_with_a_background() {
        let mut view = view();
        draw(&mut view);
        let copy = card(&view, Id::Theme).copy.rect();
        assert!(copy.w > 0);
        let out = view.on_event(&down(copy.x + 2, copy.y + 2));
        assert_eq!(out.copy, Some("ui.theme"));
        // 클립보드에 올라간 뒤에만 체크와 알림.
        assert!(!view.flash.active());
        let now = Instant::now();
        view.copied("ui.theme", now);
        assert!(view.flash.active() && view.animating(now));
        let dc = draw(&mut view);
        let (x, y, _, _) = dc
            .texts
            .iter()
            .find(|(_, _, _, s)| s == "Copied ui.theme")
            .expect("the notice");
        assert!(
            dc.round_rects
                .iter()
                .any(|(r, _, _)| r.contains(Point { x: *x, y: *y }) && r.h < 60),
            "the notice has its own background box"
        );
        // 그리지 않아도 시각으로 끝난다(실제 시간으로 본다 — 앞선 시각을 넘기면 다른 시험과 나눠 쓰는
        // 시계 `clock_ms`의 기준이 미래로 잡힌다).
        std::thread::sleep(std::time::Duration::from_millis(450));
        view.tick(Instant::now());
        assert!(!view.flash.active());
    }

    #[test]
    fn a_short_window_scrolls_by_what_is_cut_and_only_over_the_list() {
        let mut view = view();
        view.pick(Group::Behavior);
        let mut dc = RecordCtx::with_surface(820, 240);
        let theme = Theme::light();
        view.paint(&mut dc, &theme, (820, 240), 1.0, Instant::now());
        assert!(view.over > 0, "four cards do not fit in 240px");
        let over = view.over;
        let inside = Point {
            x: view.list.x + 10,
            y: view.list.y + 10,
        };
        assert!(!view.wheel(Point { x: 5, y: 5 }, 40), "not over the list");
        assert!(view.wheel(inside, 40) && view.scroll == 40);
        assert!(view.wheel(inside, 10_000) && view.scroll == over);
        assert!(!view.wheel(inside, 10), "already at the end");
        // 잘린 카드의 컨트롤은 자리가 없다(반만 보이는 컨트롤을 누르지 못한다).
        view.paint(&mut dc, &theme, (820, 240), 1.0, Instant::now());
        for c in &view.cards {
            let r = c.ctl_bounds();
            assert!(
                r.w == 0 || (r.y >= view.list.y && r.bottom() <= view.list.bottom()),
                "{:?}",
                c.entry.key
            );
        }
        // 창이 커지면 민 것이 끝에 맞춰진다.
        view.paint(&mut dc, &theme, (820, 2000), 1.0, Instant::now());
        assert_eq!((view.over, view.scroll), (0, 0));
    }

    /// 창 없이 실제 글꼴로 그려 파일로 남긴다(사람이 보는 것 — 화면에 창을 띄우지 않고 모양을 본다).
    /// `NLINK_UI_SHOT=<폴더> cargo test shot`으로 돌린다(그 변수가 없으면 아무것도 하지 않는다 — `#[ignore]`로
    /// 두지 않는 것은 게이트와 CI가 `--ignored`로 도는 시험의 수를 세기 때문이다). PPM 파일로 남긴다.
    #[test]
    fn shot_the_settings_window_drawn_without_a_window() {
        let Some(dir) = std::env::var_os("NLINK_UI_SHOT") else {
            return;
        };
        let dir = std::path::PathBuf::from(dir);
        let found = nexa_font::system_ui_font().expect("a system font");
        let font = nexa_gfx::Font::from_static(found.data, found.index).expect("font");
        let (w, h, scale) = (1640_usize, 1200_usize, 2.0_f32);
        let shoot = |view: &mut SettingsView, theme: &Theme, name: &str| {
            let mut buf = vec![0_u32; w * h];
            {
                let mut gfx = nexa_gfx::Surface::new(&mut buf, w, h);
                let mut dc = nexa_ctl::raster::RasterCtx::new(&mut gfx, &font, scale);
                view.paint(&mut dc, theme, (w as i32, h as i32), scale, Instant::now());
            }
            let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
            for px in &buf {
                out.extend_from_slice(&[(px >> 16) as u8, (px >> 8) as u8, *px as u8]);
            }
            std::fs::write(dir.join(format!("{name}.ppm")), out).expect("write");
        };
        let os = Os {
            logins: (Some(true), false),
            login_lost: false,
            service: Some(false),
            relay: Some(RelayState {
                on: true,
                own: String::new(),
            }),
        };
        let mut prefs = Prefs::default();
        prefs.set("ui.theme", "dark").expect("theme");
        prefs.set("ui.confirm_ms", "5000").expect("confirm");
        for (cat, name) in [
            (Group::General, "general"),
            (Group::Behavior, "behavior"),
            (Group::Startup, "startup"),
            (Group::Network, "network"),
        ] {
            let mut view = SettingsView::new(&prefs, SYS);
            view.macos = true;
            view.pick(cat);
            view.set_os(os.clone());
            view.set_live_relays(Some(vec!["https://relay.example/".to_owned()]));
            shoot(&mut view, &Theme::light(), name);
            if cat == Group::General {
                // 열린 콤보와 복사 알림.
                let theme = card(&view, Id::Theme).ctl_bounds();
                click(&mut view, theme);
                view.copied("ui.lang", Instant::now());
                shoot(&mut view, &Theme::dark(), "general-open-dark");
            }
        }
        let mut view = SettingsView::new(&prefs, SYS);
        view.set_query("time");
        view.search.set_text("time");
        shoot(&mut view, &Theme::light(), "search");
        let mut view = SettingsView::new(&prefs, SYS);
        view.set_status(
            "Imported /home/someone/nexa-link-ui-settings.json: 1 changed, 1 skipped (skipped: ui.nope)"
                .to_owned(),
            true,
        );
        shoot(&mut view, &Theme::light(), "status");
    }

    #[test]
    fn the_view_draws_in_both_themes_and_a_language_change_keeps_what_was_read() {
        let mut view = view();
        view.pick(Group::Startup);
        view.set_os(Os {
            logins: (Some(true), false),
            service: Some(true),
            ..Os::default()
        });
        view.set_note(Id::LoginWindow, Some(("On.".to_owned(), CardTone::Ok)));
        for theme in [Theme::light(), Theme::dark()] {
            let mut dc = RecordCtx::with_surface(820, 620);
            view.paint(&mut dc, &theme, (820, 620), 1.0, Instant::now());
            assert!(dc.texts.len() > 8);
        }
        view.rebuild(&Prefs::default(), SYS);
        assert_eq!(view.sel, (2, None));
        let dc = draw(&mut view);
        assert_eq!(view.drawn().0, 3, "the values read from the OS survive");
        assert!(says(&dc, "On."));
    }

    #[test]
    fn dragging_the_line_between_the_two_sides_changes_the_left_width_within_its_limits() {
        let mut view = view();
        let mut dc = RecordCtx::with_surface(900, 400);
        let theme = Theme::light();
        let mut paint = |view: &mut SettingsView| {
            view.paint(&mut dc, &theme, (900, 400), 1.0, Instant::now());
        };
        paint(&mut view);
        let line = view.split.rect();
        let (x, y) = (line.x + line.w / 2, line.y + 40);
        let list_x = view.list.x;
        // 올리면 좌우 화살표 · 누르면 끌기 시작(다른 것은 받지 않는다).
        view.on_event(&InputEvent::MouseMove { x, y });
        assert!(view.resizing() && !view.dragging());
        view.on_event(&down(x, y));
        assert!(view.dragging());
        // 60px 끌면 왼쪽이 60px 넓어지고 카드 목록이 그만큼 밀린다. 놓기 전에는 저장하지 않는다.
        let out = view.on_event(&InputEvent::MouseMove { x: x + 60, y });
        assert!(out.redraw && out.changes.is_empty());
        paint(&mut view);
        assert_eq!(view.nav_w.round() as i32, 190 + 60);
        assert_eq!(view.list.x, list_x + 60);
        // 한계: 오른쪽에 카드 자리(320)를 남기고, 왼쪽은 140보다 좁아지지 않는다.
        view.on_event(&InputEvent::MouseMove { x: 5000, y });
        paint(&mut view);
        assert_eq!(view.nav_w, view.nav_max);
        assert!(view.list.w >= 320 - 12, "{}", view.list.w);
        view.on_event(&InputEvent::MouseMove { x: -500, y });
        paint(&mut view);
        assert_eq!(view.nav_w, NAV_MIN);
        // 놓으면 그 폭을 저장하라고 알린다.
        view.on_event(&InputEvent::MouseMove { x: x + 30, y });
        let out = view.on_event(&InputEvent::MouseUp { x: x + 30, y });
        assert_eq!(
            out.changes,
            vec![(crate::prefs::KEY_SETTINGS_NAV_WIDTH, "220".to_owned())]
        );
        assert!(!view.dragging());
        // 저장된 값이 돌아오면 그대로 쓴다.
        let mut prefs = Prefs::default();
        prefs
            .set(crate::prefs::KEY_SETTINGS_NAV_WIDTH, "300")
            .expect("set");
        view.sync(&prefs);
        paint(&mut view);
        assert_eq!(view.list.x, list_x + 110);
    }

    #[test]
    fn in_a_wide_window_the_line_stops_at_the_widest_value_the_setting_accepts() {
        // 끌 수 있는 범위 = 설정이 받는 범위(넘으면 저장이 거절돼 폭이 옛 값으로 튄다).
        let entry = registry::find(crate::prefs::KEY_SETTINGS_NAV_WIDTH).expect("entry");
        let Kind::Int { min, max } = entry.kind else {
            panic!("not a number");
        };
        #[allow(clippy::cast_precision_loss)]
        {
            assert_eq!((min as f32, max as f32), (NAV_MIN, NAV_MAX));
        }
        let mut view = view();
        let mut dc = RecordCtx::with_surface(2000, 600);
        let theme = Theme::light();
        let mut paint = |view: &mut SettingsView| {
            view.paint(&mut dc, &theme, (2000, 600), 1.0, Instant::now());
        };
        paint(&mut view);
        let line = view.split.rect();
        let (x, y) = (line.x + line.w / 2, line.y + 40);
        view.on_event(&InputEvent::MouseMove { x, y });
        view.on_event(&down(x, y));
        view.on_event(&InputEvent::MouseMove { x: 1500, y });
        paint(&mut view);
        assert_eq!(view.nav_w, NAV_MAX);
        let out = view.on_event(&InputEvent::MouseUp { x: 1500, y });
        assert_eq!(
            out.changes,
            vec![(crate::prefs::KEY_SETTINGS_NAV_WIDTH, "600".to_owned())]
        );
        // 그 값은 저장된다.
        assert!(registry::check(out.changes[0].0, &out.changes[0].1).is_ok());
    }

    #[test]
    fn a_window_that_loses_focus_lets_go_of_what_it_held_and_closes_an_open_list() {
        let mut view = view();
        draw(&mut view);
        // 열린 목록은 닫히고, 올려 둔 분류와 끌던 경계는 풀린다.
        let combo = card(&view, Id::Theme).ctl_bounds();
        click(&mut view, combo);
        draw(&mut view);
        assert!(view.modal().is_some());
        let out = view.window_blurred();
        assert!(out.redraw && view.modal().is_none());
        let line = view.split.rect();
        view.on_event(&down(line.x + 1, line.y + 5));
        view.on_event(&InputEvent::MouseMove {
            x: line.x + 41,
            y: line.y + 5,
        });
        assert!(view.dragging());
        let out = view.window_blurred();
        assert!(!view.dragging() && !view.resizing());
        assert_eq!(
            out.changes.len(),
            1,
            "the width is saved where it was let go"
        );
        // 끄면(`ui.menus_close_on_blur=off`) 목록은 열린 채로 둔다.
        let mut prefs = Prefs::default();
        prefs
            .set(crate::prefs::KEY_MENUS_CLOSE_ON_BLUR, "off")
            .expect("set");
        view.sync(&prefs);
        draw(&mut view);
        let combo = card(&view, Id::Theme).ctl_bounds();
        click(&mut view, combo);
        draw(&mut view);
        assert!(view.modal().is_some());
        view.window_blurred();
        assert!(view.modal().is_some());
    }

    #[test]
    fn the_scrollbar_shows_while_scrolling_thickens_under_the_pointer_and_hides_later() {
        use std::time::Duration;
        let mut view = view();
        view.pick(Group::Behavior);
        let mut dc = RecordCtx::with_surface(820, 240);
        let theme = Theme::light();
        let t0 = Instant::now();
        let hide = Duration::from_millis(nexa_ctl::controls::scroll::hide_delay_ms());
        view.paint(&mut dc, &theme, (820, 240), 1.0, t0);
        assert!(view.over > 0);
        // 굴리기 전에는 보이지 않고, 가만히 있는 창을 깨우지도 않는다.
        assert!(!view.bars.is_visible() && !view.animating(t0));
        let inside = Point {
            x: view.list.x + 10,
            y: view.list.y + 10,
        };
        // 굴리면 드러난다 — 숨을 때까지는 시각을 받아야 한다.
        assert!(view.wheel(inside, 30));
        assert!(view.bars.is_visible() && view.animating(t0));
        assert!(view.tick(t0));
        // 그 시간 안에는 그대로, 지나면 숨고 창은 다시 잠든다.
        view.tick(t0 + hide / 2);
        assert!(view.bars.is_visible());
        assert!(view.tick(t0 + hide + Duration::from_millis(1)));
        assert!(!view.bars.is_visible() && !view.animating(t0 + hide * 2));
        // 다시 굴리고 막대 위에 올리면(굵어진다) 시간이 지나도 숨지 않는다. 떠나면 그때부터 센다.
        view.wheel(inside, 10);
        view.tick(t0 + hide * 2);
        let thumb = |view: &SettingsView| {
            ScrollBars::v_thumb_for_test(view.vp, view.over + view.vp.h, view.scroll, 1.0)
                .expect("a thumb")
        };
        let at = thumb(&view);
        let (x, y) = (at.x + at.w / 2, at.y + at.h / 2);
        view.on_event(&InputEvent::MouseMove { x, y });
        assert!(view.tick(t0 + hide * 2), "thicker under the pointer");
        view.tick(t0 + hide * 5);
        assert!(view.bars.is_visible());
        // 누르고 끌면 목록이 따라 밀린다 — 끄는 동안 카드는 그 입력을 받지 않는다.
        let before = view.scroll;
        view.on_event(&down(x, y));
        assert!(view.dragging());
        let out = view.on_event(&InputEvent::MouseMove { x, y: y + 20 });
        assert!(out.redraw && view.scroll > before);
        view.on_event(&InputEvent::MouseUp { x, y: y + 20 });
        assert!(!view.dragging());
        // 커서가 창을 떠나면 굵은 모습이 풀리고, 시간이 지나면 숨는다.
        view.pointer_gone();
        view.tick(t0 + hide * 6);
        assert!(view.bars.is_visible());
        view.tick(t0 + hide * 7 + Duration::from_millis(1));
        assert!(!view.bars.is_visible());
    }
}
