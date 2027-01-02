//! 허용 목록에 기기를 더하는 줄 — 기기를 적는 칸 · 서비스 고르기(rdp · vnc · ssh) · Add 버튼.
//!
//! 창에만 있는 기능이 아니다(DR-18): 누르면 명령줄 `nexa-link allow <기기> <서비스들>`을 그대로 돌린다
//! (`main::add_device`). 그래서 적을 수 있는 것도 명령줄과 같다 — 전체 ID · 붙인 이름 · ID 앞부분. 그것을
//! 전체 ID로 푸는 곳은 여전히 명령줄의 한 자리다(DR-35). 창은 허용 목록 파일을 만지지 않는다.
//!
//! 이름 칸(비워도 된다)에 적은 것이 있으면 허용이 된 뒤 `nexa-link alias <이름> <기기>`를 이어서 돌린다 —
//! 이름의 규칙은 core의 것(`alias::check_name`)으로 미리 보고, 이름 파일도 창은 만지지 않는다.

use std::ffi::OsString;
use std::path::Path;

use nexa_ctl::controls::button::Button;
use nexa_ctl::controls::checkbox::Checkbox;
use nexa_ctl::controls::textbox::TextBox;
use nexa_ctl::controls::Control;
use nexa_ctl::draw::{DrawCtx, FontSlot};
use nexa_ctl::event::InputEvent;
use nexa_ctl::geom::{Point, Rect};
use nexa_ctl::theme::Theme;
use nexa_ctl::widget::{Invalidations, Widget};
use nlink_core::alias::PeerRef;
use nlink_core::service::Service;

use crate::i18n::{t, tf, Msg};

/// 고를 수 있는 서비스(처음에는 첫째만 골라 둔다). 그 밖의 것(`tcp:<포트>` · `udp:<포트>` · 기한 `--for`)은
/// 명령줄 `nexa-link allow`로 준다.
pub(crate) const SERVICES: [Service; 3] = [Service::Rdp, Service::Vnc, Service::Ssh];

/// 칸이 받는 글자 수 — 기기 ID(66글자 안팎)와 이름(32글자)이 넉넉히 들어간다.
const MAX_CHARS: usize = 80;

/// 칸이 받는 글자 — 빈칸 없는 ASCII만(ID · 이름 · ID 앞부분이 모두 그렇다).
fn id_char(c: char) -> bool {
    c.is_ascii_graphic()
}

/// 더하라고 청한 것.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ask {
    pub(crate) peer: PeerRef,
    pub(crate) services: Vec<Service>,
    /// 붙일 이름(소문자 · 규칙을 지난 것) — 없으면 이름은 건드리지 않는다.
    pub(crate) name: Option<String>,
}

/// 이름 칸이 받는 글자 — 이름에 쓰는 글자만(대문자는 받아서 소문자로 바꾼다 · 명령줄과 같다).
fn name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-'
}

/// 이름 칸의 글을 읽는다(순수): 비었으면 이름 없음, 아니면 명령줄 `alias`와 같은 규칙(core의 `check_name`)을
/// 지나야 한다 — 틀린 이름은 프로그램을 돌리기 전에 거절한다.
pub(crate) fn read_name(text: &str) -> Result<Option<String>, String> {
    let name = text.trim().to_ascii_lowercase();
    if name.is_empty() {
        return Ok(None);
    }
    nlink_core::alias::check_name(&name)
        .map(|()| Some(name))
        .map_err(|e| tf(Msg::AddBadName, &[&e]))
}

/// `nexa-link`에 넘길 인자(순수): `alias <이름> <기기> --home <폴더>`. 기기는 기기 칸에 적은 그대로다 —
/// 명령줄 `alias`는 전체 ID · 이미 붙인 이름 · 아는 기기의 ID 앞부분을 모두 받는다.
pub(crate) fn alias_args(home: &Path, name: &str, peer: &PeerRef) -> Vec<OsString> {
    vec![
        "alias".into(),
        name.into(),
        peer.to_string().into(),
        "--home".into(),
        home.as_os_str().to_owned(),
    ]
}

/// 허용도 되고 이름도 붙었을 때 알릴 글(순수).
///
/// `stdout` = `nexa-link alias`가 낸 글. 그 이름이 다른 기기에 붙어 있었으면 명령줄은 `<이름> = <ID> (was <옛 ID>)`를
/// 낸다 — 그때는 이름이 어느 기기에서 옮겨 왔는지(앞 8글자)를 덧붙인다(묻지 않고 옮기므로 알려는 준다).
pub(crate) fn named_remark(added: &str, name: &str, stdout: &str) -> String {
    let moved_from = stdout.lines().find_map(|line| {
        let old = line.trim().strip_suffix(')')?.rsplit_once(" (was ")?.1;
        // 기기 ID로 읽히는 것만 믿는다(다른 글을 화면에 옮기지 않는다).
        old.parse::<nlink_core::id::PeerId>().ok()?;
        Some(crate::model::short_id(old).to_owned())
    });
    match moved_from {
        Some(old) => tf(Msg::AddNamedMoved, &[&added, &name, &old]),
        None => tf(Msg::AddNamed, &[&added, &name]),
    }
}

/// 허용은 됐는데 이름을 붙이지 못했을 때 알릴 글(순수) — 기기는 더해졌다는 것과 이름이 안 된 까닭을 함께.
pub(crate) fn unnamed_remark(added: &str, name: &str, why: &str) -> String {
    tf(Msg::AddNotNamed, &[&added, &name, &why])
}

/// 적은 글을 기기를 가리키는 말로 읽는다(순수) — 명령줄과 같은 읽기(`PeerRef`)다. 읽지 못하는 글은 프로그램을
/// 돌리기 전에 거절한다. `-`로 시작하는 글은 명령줄의 옵션으로 읽힐 수 있으므로 받지 않는다.
pub(crate) fn read_peer(text: &str) -> Result<PeerRef, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err(t(Msg::AddNeedsDevice).to_owned());
    }
    if text.starts_with('-') || text.chars().any(|c| !id_char(c)) {
        return Err(t(Msg::AddNotADevice).to_owned());
    }
    text.parse::<PeerRef>()
        .map_err(|e| tf(Msg::AddBadDevice, &[&e]))
}

/// Add를 누를 수 있는가(순수) — 적은 것이 있고 · 서비스를 하나는 골랐고 · 앞서 시킨 것이 끝났을 때.
pub(crate) fn can_add(text: &str, any_service: bool, busy: bool) -> bool {
    !text.trim().is_empty() && any_service && !busy
}

/// `nexa-link`에 넘길 인자(순수): `allow <기기> <서비스,서비스> --home <폴더>`.
pub(crate) fn allow_args(home: &Path, ask: &Ask) -> Vec<OsString> {
    let services: Vec<String> = ask.services.iter().map(ToString::to_string).collect();
    vec![
        "allow".into(),
        ask.peer.to_string().into(),
        services.join(",").into(),
        "--home".into(),
        home.as_os_str().to_owned(),
    ]
}

/// 됐을 때 알릴 글(순수). 명령줄은 새로 허용한 서비스마다 `allowed <기기> <서비스>` 한 줄을 낸다 — 한 줄도
/// 없으면 이미 허용돼 있던 것이다.
pub(crate) fn added_remark(stdout: &str, ask: &Ask) -> String {
    let added: Vec<&str> = stdout
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            match (words.next(), words.next(), words.next()) {
                (Some("allowed"), Some(_), Some(service)) => Some(service),
                _ => None,
            }
        })
        .collect();
    // 전체 ID는 목록처럼 앞 8글자로, 이름 · 앞부분은 적은 그대로.
    let who = match &ask.peer {
        PeerRef::Id(id) => crate::model::short_id(&id.to_string()).to_owned(),
        PeerRef::Word(word) => word.clone(),
    };
    if added.is_empty() {
        tf(Msg::AddAlready, &[&who])
    } else {
        tf(Msg::AddDone, &[&added.join(","), &who])
    }
}

/// 두 칸 사이(논리 픽셀).
const FIELD_GAP: f32 = 8.0;

/// 두 칸에 쓸 수 있는 폭을 나눈다(순수): (기기 칸 · 이름 칸). 기기 칸이 먼저다 — 이름 칸은 셋 가운데 하나를
/// 넘지 않고(위로 130), 그것을 떼면 기기 칸이 160보다 좁아지는 줄에서는 이름 칸을 두지 않는다(0).
pub(crate) fn field_widths(avail: i32, scale: f32) -> (i32, i32) {
    #[allow(clippy::cast_possible_truncation)]
    let px = |v: f32| (v * scale).round() as i32;
    let name = (avail / 3).min(px(130.0));
    let id = avail - name - px(FIELD_GAP);
    if id < px(160.0) || name < px(70.0) {
        (avail, 0)
    } else {
        (id, name)
    }
}

/// 그 줄의 컨트롤들.
#[derive(Debug)]
pub(crate) struct AddRow {
    id: TextBox,
    /// 붙일 이름(비워도 된다). 줄이 좁으면 자리를 얻지 못한다(기기 칸이 먼저다).
    name: TextBox,
    checks: [Checkbox; 3],
    add: Button,
    /// 시킨 일이 돌고 있다(끝날 때까지 다시 누르지 못한다).
    busy: bool,
    /// 누른 결과 — 창이 가져간다: 더할 것, 또는 보내기 전에 거절한 까닭.
    asked: Option<Result<Ask, String>>,
}

impl Default for AddRow {
    fn default() -> Self {
        let mut id = TextBox::new(t(Msg::AddPlaceholder));
        id.set_char_filter(Some(id_char));
        id.set_max_chars(MAX_CHARS);
        let mut name = TextBox::new(t(Msg::AddNamePlaceholder));
        name.set_char_filter(Some(name_char));
        name.set_max_chars(nlink_core::alias::MAX_NAME_LEN);
        let mut at = 0;
        let checks = SERVICES.map(|service| {
            at += 1;
            Checkbox::new(service.to_string(), at == 1)
        });
        Self {
            id,
            name,
            checks,
            add: Button::new(t(Msg::Add)),
            busy: false,
            asked: None,
        }
    }
}

impl AddRow {
    /// 지금 적혀 있는 글.
    #[cfg(test)]
    pub(crate) fn text(&self) -> String {
        self.id.text()
    }

    fn picked(&self) -> Vec<Service> {
        SERVICES
            .iter()
            .zip(&self.checks)
            .filter(|(_, c)| c.is_checked())
            .map(|(s, _)| *s)
            .collect()
    }

    /// 이름 칸에 자리가 있는가(줄이 좁으면 없다 — `field_widths`).
    fn name_shown(&self) -> bool {
        self.name.bounds().w > 0
    }

    fn ready(&self) -> bool {
        can_add(&self.id.text(), !self.picked().is_empty(), self.busy)
    }

    /// 그려지지 않는 동안에는 자리가 없다(누를 수 없다).
    pub(crate) fn hide(&mut self) {
        let mut inv = Invalidations::default();
        self.id.set_bounds(Rect::default(), &mut inv);
        self.name.set_bounds(Rect::default(), &mut inv);
        for c in &mut self.checks {
            c.set_bounds(Rect::default(), &mut inv);
        }
        self.add.set_bounds(Rect::default(), &mut inv);
    }

    /// 줄에 놓고 그린다: `[기기 칸 ........] [v] rdp [ ] vnc [ ] ssh [Add]`. `row` = 줄의 자리(왼쪽 끝 ~ 오른쪽 끝),
    /// `button_w` = 다른 줄의 버튼과 같은 폭.
    pub(crate) fn paint(
        &mut self,
        dc: &mut dyn DrawCtx,
        theme: &Theme,
        row: Rect,
        button_w: i32,
        scale: f32,
    ) {
        #[allow(clippy::cast_possible_truncation)]
        let px = |v: f32| (v * scale).round() as i32;
        let mut inv = Invalidations::default();
        // 언어가 바뀌었을 수 있다 — 글은 그릴 때마다 맞춘다.
        self.id.set_placeholder(t(Msg::AddPlaceholder));
        self.name.set_placeholder(t(Msg::AddNamePlaceholder));
        if self.add.label() != t(Msg::Add) {
            self.add.set_label(t(Msg::Add));
        }
        let button = Rect::new(row.x + row.w - button_w, row.y, button_w, row.h);
        self.add.set_scale(scale);
        self.add.set_bounds(button, &mut inv);
        self.add.set_enabled(self.ready());
        // 서비스 상자는 버튼 앞에 오른쪽부터 놓는다 — 남는 폭이 기기 칸이다.
        let mut right = button.x - px(10.0);
        dc.select_font(FontSlot::Base, false);
        for (check, service) in self.checks.iter_mut().zip(SERVICES).rev() {
            let w = px(24.0) + dc.text_width(&service.to_string()) + px(6.0);
            right -= w;
            check.set_scale(scale);
            check.set_bounds(Rect::new(right, row.y, w, row.h), &mut inv);
        }
        let (id_w, name_w) = field_widths((right - px(8.0) - row.x).max(0), scale);
        self.id.set_scale(scale);
        self.id
            .set_bounds(Rect::new(row.x, row.y, id_w, row.h), &mut inv);
        self.id.paint(dc, theme);
        self.name.set_scale(scale);
        if name_w > 0 {
            let x = row.x + id_w + px(FIELD_GAP);
            self.name
                .set_bounds(Rect::new(x, row.y, name_w, row.h), &mut inv);
            dc.select_font(FontSlot::Base, false);
            self.name.paint(dc, theme);
        } else {
            // 자리가 없는 칸은 포커스도 쥐지 않는다.
            self.name.set_bounds(Rect::default(), &mut inv);
            self.name.set_focused(false);
        }
        dc.select_font(FontSlot::Base, false);
        for check in &self.checks {
            check.paint(dc, theme);
        }
        dc.select_font(FontSlot::Base, false);
        self.add.paint(dc, theme);
        dc.select_font(FontSlot::Base, false);
    }

    /// 마우스 입력. 다시 그려야 하면 `true`.
    pub(crate) fn on_event(&mut self, ev: &InputEvent) -> bool {
        let mut inv = Invalidations::default();
        let mut redraw = false;
        if let InputEvent::MouseDown { x, y, .. } = *ev {
            for field in [&mut self.id, &mut self.name] {
                let over = field.bounds().contains(Point { x, y });
                redraw |= over != field.is_focused();
                field.set_focused(over);
            }
        }
        self.id.on_event(ev, &mut inv);
        self.name.on_event(ev, &mut inv);
        redraw |= self.name.take_changed().is_some();
        for check in &mut self.checks {
            check.on_event(ev, &mut inv);
            redraw |= check.take_toggled().is_some();
        }
        self.add.on_event(ev, &mut inv);
        // 누른 버튼에 포커스 테가 남지 않게(이 창의 다른 버튼과 같다).
        self.add.set_focused(false);
        if self.add.take_clicked() {
            self.submit();
            redraw = true;
        }
        redraw |= self.id.take_changed().is_some();
        redraw || !inv.is_empty()
    }

    /// 포커스가 있는 칸으로 가는 키 · 글자(칸에 포커스가 있을 때만 부른다). Enter = Add(어느 칸에서든) ·
    /// Tab = 기기 칸 ↔ 이름 칸. 다시 그려야 하면 `true`.
    pub(crate) fn on_key(&mut self, ev: &InputEvent) -> bool {
        if !self.focused() {
            return false;
        }
        if matches!(
            ev,
            InputEvent::Key {
                key: nexa_ctl::event::Key::Tab,
                ..
            }
        ) {
            // 이름 칸에 자리가 없으면(줄이 좁다) 옮겨 갈 곳이 없다.
            if self.name.bounds().w > 0 {
                let to_name = self.id.is_focused();
                self.id.set_focused(!to_name);
                self.name.set_focused(to_name);
            }
            return true;
        }
        let mut inv = Invalidations::default();
        let field = if self.id.is_focused() {
            &mut self.id
        } else {
            &mut self.name
        };
        field.on_event(ev, &mut inv);
        let _ = field.take_changed();
        if field.take_committed().is_some() {
            self.submit();
        }
        true
    }

    /// Add — 누를 수 없는 때(빈 칸 · 서비스 없음 · 도는 중)에는 아무 일도 하지 않는다.
    fn submit(&mut self) {
        if !self.ready() {
            return;
        }
        // 둘 다 프로그램을 돌리기 전에 읽는다 — 이름이 틀리면 허용도 하지 않는다(반만 되는 일이 없게).
        // 줄이 좁아 이름 칸이 빠져 있으면(자리가 없다) 보이지 않는 글은 쓰지 않는다 — 글은 남는다.
        let name = if self.name_shown() {
            read_name(&self.name.text())
        } else {
            Ok(None)
        };
        self.asked = Some(read_peer(&self.id.text()).and_then(|peer| {
            Ok(Ask {
                peer,
                services: self.picked(),
                name: name?,
            })
        }));
    }

    /// 누른 결과를 가져간다(한 번만). `Ok`를 가져가면 끝났다고 알릴 때([`AddRow::done`])까지 다시 누르지 못한다.
    pub(crate) fn take_ask(&mut self) -> Option<Result<Ask, String>> {
        let asked = self.asked.take();
        self.busy |= matches!(asked, Some(Ok(_)));
        asked
    }

    /// 시킨 일이 끝났다 — 됐으면 칸을 비운다(안 됐으면 고쳐 다시 누를 수 있게 그대로 둔다).
    pub(crate) fn done(&mut self, ok: bool) {
        self.busy = false;
        if ok {
            self.id.set_text("");
            // 쓰이지 않은 이름(칸이 빠져 있었다)은 그대로 둔다.
            if self.name_shown() {
                self.name.set_text("");
            }
        }
    }

    /// 기기 칸에 포커스가 있는가 — 있으면 창이 키를 이리로 보낸다.
    pub(crate) fn focused(&self) -> bool {
        self.id.is_focused() || self.name.is_focused()
    }

    /// 포커스를 놓는다(Esc · 창을 떠날 때). 놓은 것이 있었으면 `true`.
    pub(crate) fn blur(&mut self) -> bool {
        let was = self.focused();
        self.id.set_focused(false);
        self.name.set_focused(false);
        was
    }

    /// 포커스가 있는 칸(복사 · 잘라내기 · 붙여넣기의 대상).
    pub(crate) fn input(&mut self) -> Option<&mut TextBox> {
        if self.id.is_focused() {
            Some(&mut self.id)
        } else if self.name.is_focused() {
            Some(&mut self.name)
        } else {
            None
        }
    }

    /// 기기 칸의 자리.
    #[cfg(test)]
    pub(crate) fn id_rect(&self) -> Rect {
        self.id.bounds()
    }

    /// Add 버튼의 자리(알림이 이 옆에 뜬다).
    pub(crate) fn button_rect(&self) -> Rect {
        self.add.bounds()
    }

    /// 시각을 알린다(깜박이는 커서 · 버튼의 밝기). 다시 그려야 하면 `true`.
    pub(crate) fn tick(&mut self, at_ms: u64) -> bool {
        let caret = self.id.tick(at_ms) | self.name.tick(at_ms);
        self.add.tick(at_ms) || caret
    }

    /// 움직이는 것이 있는가(커서가 깜박인다 · 버튼이 밝아지는 중).
    pub(crate) fn moving(&self) -> bool {
        self.id.is_animating() || self.name.is_animating() || self.add.is_animating()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nlink_core::id::PeerId;

    fn whole() -> String {
        PeerId::from_bytes([7; 32]).to_string()
    }

    #[test]
    fn what_is_typed_is_read_the_way_the_command_line_reads_it() {
        let id = whole();
        assert_eq!(
            read_peer(&format!("  {id}\n")),
            Ok(PeerRef::Id(PeerId::from_bytes([7; 32])))
        );
        // 붙인 이름과 ID 앞부분은 풀지 않은 말로 넘긴다 — 푸는 곳은 명령줄 한 자리다.
        assert_eq!(
            read_peer("Office-PC"),
            Ok(PeerRef::Word("office-pc".into()))
        );
        assert_eq!(read_peer(&id[..10]), Ok(PeerRef::Word(id[..10].to_owned())));
        assert!(read_peer("").is_err() && read_peer("   ").is_err());
        // 옵션으로 읽힐 글 · 빈칸이 낀 글 · ASCII가 아닌 글은 프로그램을 돌리기 전에 거절한다.
        for bad in ["--system", "-h", "two words", "기기", "a\tb"] {
            assert!(read_peer(bad).is_err(), "{bad}");
        }
        // 전체 길이를 다 쳤는데 틀린 ID는 오타다(앞부분으로 넘기지 않는다).
        let mut typo = id.clone();
        typo.pop();
        typo.push(if id.ends_with('a') { 'b' } else { 'a' });
        if typo.parse::<PeerId>().is_err() {
            assert!(read_peer(&typo).is_err());
        }
    }

    /// 조건 셋이 저마다 혼자 결과를 바꾼다(MC/DC).
    #[test]
    fn add_needs_a_device_a_service_and_no_run_in_flight() {
        assert!(can_add("x", true, false));
        assert!(!can_add("  ", true, false), "nothing typed");
        assert!(!can_add("x", false, false), "no service picked");
        assert!(!can_add("x", true, true), "the last one is still running");
    }

    #[test]
    fn the_arguments_are_the_allow_command_with_this_folder() {
        let ask = Ask {
            peer: read_peer(&whole()).expect("id"),
            services: vec![Service::Rdp, Service::Ssh],
            name: None,
        };
        let args = allow_args(Path::new("/tmp/nlink-home"), &ask);
        let want = ["allow", &whole(), "rdp,ssh", "--home", "/tmp/nlink-home"];
        assert_eq!(args, want.map(OsString::from));
        // 기기는 언제나 한 인자이고 옵션 꼴이 아니다.
        assert!(!args[1].to_string_lossy().starts_with('-'));
    }

    #[test]
    fn the_remark_names_what_was_newly_allowed_or_says_it_already_was() {
        let ask = Ask {
            peer: read_peer(&whole()).expect("id"),
            services: vec![Service::Rdp, Service::Vnc],
            name: None,
        };
        let short = crate::model::short_id(&whole()).to_owned();
        assert_eq!(
            added_remark("allowed nlabc rdp\nallowed nlabc vnc\n", &ask),
            format!("allowed rdp,vnc for {short}")
        );
        assert_eq!(
            added_remark("", &ask),
            format!("{short} was already allowed (nothing changed)")
        );
        let named = Ask {
            peer: PeerRef::Word("office".into()),
            services: vec![Service::Rdp],
            name: None,
        };
        assert_eq!(
            added_remark("allowed nlabc rdp\n", &named),
            "allowed rdp for office"
        );
    }

    /// 이름은 명령줄 `alias`와 같은 규칙으로 미리 본다(core의 `check_name`) — 비우면 이름 없음.
    #[test]
    fn the_name_is_optional_and_checked_by_the_rule_the_command_line_uses() {
        assert_eq!(read_name(""), Ok(None));
        assert_eq!(read_name("   "), Ok(None));
        assert_eq!(read_name(" Office-PC "), Ok(Some("office-pc".into())));
        let long = "a".repeat(nlink_core::alias::MAX_NAME_LEN + 1);
        for bad in [
            "9lives",
            "my_pc",
            "office-",
            "nlabcd",
            "--home",
            "two words",
            long.as_str(),
        ] {
            let lowered = bad.trim().to_ascii_lowercase();
            assert!(nlink_core::alias::check_name(&lowered).is_err(), "{bad}");
            assert!(read_name(bad).is_err(), "{bad}");
        }
        // 창이 받는 이름은 언제나 core가 받는 이름이다.
        for good in ["a", "office", "pc-2"] {
            assert_eq!(read_name(good), Ok(Some(good.to_owned())));
            assert!(nlink_core::alias::check_name(good).is_ok());
        }
    }

    #[test]
    fn the_alias_arguments_name_the_device_the_way_it_was_typed() {
        let home = Path::new("/tmp/nlink-home");
        let id = read_peer(&whole()).expect("id");
        let want = ["alias", "office", &whole(), "--home", "/tmp/nlink-home"];
        assert_eq!(alias_args(home, "office", &id), want.map(OsString::from));
        // ID 앞부분 · 이미 붙인 이름도 그대로 넘긴다 — 명령줄 `alias`가 받고, 푸는 곳도 거기다.
        let start = PeerRef::Word(whole()[..10].to_owned());
        assert_eq!(
            alias_args(home, "office", &start)[2],
            OsString::from(&whole()[..10])
        );
        // 이름도 기기도 옵션 꼴이 아니다.
        assert!(alias_args(home, "office", &id)[1..3]
            .iter()
            .all(|a| !a.to_string_lossy().starts_with('-')));
    }

    #[test]
    fn the_remarks_tell_a_name_that_was_set_from_one_that_was_not() {
        assert_eq!(
            named_remark("allowed rdp for nlabcdef", "office", "office = nlxyz\n"),
            "allowed rdp for nlabcdef, named office"
        );
        // 이름이 다른 기기에서 옮겨 왔으면 그 기기(앞 8글자)를 덧붙인다 — 명령줄이 낸 줄에서 읽는다.
        let (new, old) = (whole(), PeerId::from_bytes([3; 32]).to_string());
        assert_eq!(
            named_remark(
                "allowed rdp for x",
                "office",
                &format!("office = {new} (was {old})\n")
            ),
            format!(
                "allowed rdp for x, named office (the name was on {})",
                &old[..8]
            )
        );
        // 기기 ID로 읽히지 않는 글은 옮기지 않는다.
        assert_eq!(
            named_remark(
                "allowed rdp for x",
                "office",
                "office = a (was something else)\n"
            ),
            "allowed rdp for x, named office"
        );
        assert_eq!(named_remark("a", "office", ""), "a, named office");
        let partly = unnamed_remark("allowed rdp for nlabcdef", "office", "names: locked");
        assert_eq!(
            partly,
            "allowed rdp for nlabcdef, but the name office was not set: names: locked"
        );
    }

    /// 기기 칸이 먼저다: 넉넉하면 이름 칸은 130까지, 좁으면 셋 가운데 하나, 더 좁으면 이름 칸이 없다.
    #[test]
    fn the_device_field_comes_first_when_the_line_is_narrow() {
        assert_eq!(field_widths(600, 1.0), (462, 130));
        assert_eq!(field_widths(300, 1.0), (192, 100));
        assert_eq!(
            field_widths(240, 1.0),
            (240, 0),
            "the device field would be under 160"
        );
        assert_eq!(field_widths(0, 1.0), (0, 0));
        // 배율이 달라도 같은 모양이다.
        assert_eq!(field_widths(1200, 2.0), (924, 260));
        for avail in (0..900).step_by(7) {
            let (id, name) = field_widths(avail, 1.0);
            assert!(id >= 0 && name >= 0 && id + name <= avail, "{avail}");
            assert!(name == 0 || id >= 160, "{avail}");
        }
    }

    #[test]
    fn tab_moves_between_the_two_fields_and_enter_adds_from_either() {
        let mut row = placed();
        type_in(&mut row, &whole());
        let tab = InputEvent::Key {
            key: nexa_ctl::event::Key::Tab,
            shift: false,
            primary: false,
        };
        row.on_key(&tab);
        assert!(row.name.is_focused() && !row.id.is_focused());
        for c in "Office".chars() {
            row.on_key(&InputEvent::Char { c, now_ms: 0 });
        }
        assert_eq!(row.text(), whole(), "the device field is untouched");
        row.on_key(&InputEvent::Key {
            key: nexa_ctl::event::Key::Enter,
            shift: false,
            primary: false,
        });
        let ask = row.take_ask().expect("asked").expect("fine");
        assert_eq!(ask.name.as_deref(), Some("office"));
        assert_eq!(ask.peer.to_string(), whole());
        // 이름만 안 됐으면 두 칸이 남는다(고쳐서 다시 누른다) · 다 됐으면 둘 다 비운다.
        row.done(false);
        assert_eq!(
            (row.text(), row.name.text()),
            (whole(), "Office".to_owned())
        );
        row.on_key(&tab);
        assert!(row.id.is_focused());
        // 틀린 이름은 허용도 하지 않는다(프로그램을 돌리기 전에 거절).
        row.on_key(&tab);
        row.on_key(&InputEvent::Char { c: '-', now_ms: 0 });
        let add = row.button_rect();
        click(&mut row, add);
        assert!(matches!(row.take_ask(), Some(Err(_))));
        row.done(true);
        assert_eq!(
            (row.text(), row.name.text()),
            (String::new(), String::new())
        );
        // 이름 칸에 자리가 없으면 Tab은 기기 칸에 머문다.
        let mut inv = Invalidations::default();
        row.name.set_bounds(Rect::default(), &mut inv);
        let id = row.id.bounds();
        click(&mut row, id);
        row.on_key(&tab);
        assert!(row.id.is_focused());
    }

    /// 줄이 좁아 이름 칸이 빠져 있으면 거기 남은 글은 쓰지 않는다 — 글은 남는다(넓어지면 다시 보인다).
    #[test]
    fn a_name_left_in_a_field_that_is_not_shown_is_not_used() {
        let mut row = placed();
        type_in(&mut row, &whole());
        row.name.set_text("office");
        let mut inv = Invalidations::default();
        row.name.set_bounds(Rect::default(), &mut inv);
        let add = row.button_rect();
        click(&mut row, add);
        let ask = row.take_ask().expect("asked").expect("fine");
        assert_eq!(ask.name, None);
        row.done(true);
        assert_eq!(
            (row.text(), row.name.text()),
            (String::new(), "office".to_owned())
        );
        // 틀린 글이 남아 있어도 더하기를 막지 않는다.
        row.name.set_text("-");
        type_in(&mut row, &whole());
        click(&mut row, add);
        assert!(matches!(row.take_ask(), Some(Ok(Ask { name: None, .. }))));
    }

    fn click(row: &mut AddRow, at: Rect) -> bool {
        let (x, y) = (at.x + at.w / 2, at.y + at.h / 2);
        let down = row.on_event(&InputEvent::MouseDown {
            x,
            y,
            shift: false,
            primary: false,
        });
        row.on_event(&InputEvent::MouseUp { x, y }) || down
    }

    fn placed() -> AddRow {
        let mut row = AddRow::default();
        row.add.set_click_guard_ms(Some(0));
        let mut inv = Invalidations::default();
        row.id.set_bounds(Rect::new(0, 0, 120, 24), &mut inv);
        row.name.set_bounds(Rect::new(124, 0, 76, 24), &mut inv);
        for (i, c) in row.checks.iter_mut().enumerate() {
            c.set_bounds(Rect::new(210 + 60 * i as i32, 0, 56, 24), &mut inv);
        }
        row.add.set_bounds(Rect::new(400, 0, 80, 24), &mut inv);
        row
    }

    fn type_in(row: &mut AddRow, text: &str) {
        let at = row.id.bounds();
        click(row, at);
        assert!(row.focused());
        for c in text.chars() {
            row.on_key(&InputEvent::Char { c, now_ms: 0 });
        }
    }

    #[test]
    fn add_asks_once_with_what_was_typed_and_picked_and_clears_only_on_success() {
        let mut row = placed();
        // 빈 칸에서는 눌러도 아무 일이 없다.
        let add = row.button_rect();
        click(&mut row, add);
        assert_eq!(row.take_ask(), None);
        type_in(&mut row, &whole());
        assert_eq!(row.text(), whole());
        // vnc도 고른다.
        let vnc = row.checks[1].bounds();
        click(&mut row, vnc);
        click(&mut row, add);
        let ask = row.take_ask().expect("asked").expect("a device");
        assert_eq!(ask.peer.to_string(), whole());
        assert_eq!(ask.services, [Service::Rdp, Service::Vnc]);
        assert_eq!(row.take_ask(), None, "taken once");
        // 도는 동안에는 다시 누르지 못한다.
        click(&mut row, add);
        assert_eq!(row.take_ask(), None);
        // 안 됐으면 글이 남고, 됐으면 비운다.
        row.done(false);
        assert_eq!(row.text(), whole());
        click(&mut row, add);
        assert!(matches!(row.take_ask(), Some(Ok(_))));
        row.done(true);
        assert_eq!(row.text(), "");
    }

    #[test]
    fn enter_adds_and_a_wrong_word_is_refused_before_anything_runs() {
        let mut row = placed();
        type_in(&mut row, "office");
        row.on_key(&InputEvent::Key {
            key: nexa_ctl::event::Key::Enter,
            shift: false,
            primary: false,
        });
        assert!(
            matches!(row.take_ask(), Some(Ok(Ask { peer: PeerRef::Word(w), .. })) if w == "office")
        );
        row.done(true);
        type_in(&mut row, "--system");
        let add = row.button_rect();
        click(&mut row, add);
        assert!(
            matches!(row.take_ask(), Some(Err(_))),
            "refused, nothing to run"
        );
        // 거절은 도는 일이 아니다 — 고쳐서 바로 다시 누를 수 있다.
        assert!(row.ready());
        // 서비스를 모두 끄면 누를 수 없다.
        let rdp = row.checks[0].bounds();
        click(&mut row, rdp);
        assert!(!row.ready());
        // 칸 밖을 누르면 포커스를 놓고, 그 뒤의 키는 받지 않는다.
        row.on_event(&InputEvent::MouseDown {
            x: 390,
            y: 100,
            shift: false,
            primary: false,
        });
        assert!(!row.focused() && !row.on_key(&InputEvent::Char { c: 'x', now_ms: 0 }));
    }
}
