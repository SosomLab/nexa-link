//! 창의 설정을 파일로 내보내고 가져온다(형제 nexa-sql의 설정 내보내기 · 가져오기와 같은 꼴 —
//! `nsql-settings/src/json.rs`: 키를 점으로 나눠 겹친 JSON · `_`로 시작하는 키는 안내라 가져올 때 건너뛴다 ·
//! 모르는 키와 받지 않는 값은 건너뛰고 무엇을 건너뛰었는지 알린다 · 바뀐 키만 적용한다).
//!
//! 범위는 **창의 설정(`ui.conf`)뿐**이다. 터널의 `settings.conf`는 창이 직접 만지지 않으므로(DR-18) 여기에 없고,
//! 그래서 비밀(`net.relay_token`)이 실릴 길도 없다. 로그인 항목 · 시스템 서비스 · 릴레이처럼 `ui.conf`에 적히지
//! 않는 항목도 없다. 창의 모양(이 PC에서만 뜻이 있는 것 — 분류 목록의 폭)은 내보내지 않는다.
//!
//! 창의 버튼과 명령줄(`--export` · `--import`)이 같은 함수를 쓴다(DR-18).

use std::path::Path;

use crate::prefs::Prefs;
use crate::registry::{self, Entry, Kind};

/// 내보내지 않는 키 — 이 PC의 창 모양(다른 PC로 옮길 값이 아니다). 파일에 들어 있으면 가져오기는 받는다.
const STATE_KEYS: &[&str] = &[
    crate::prefs::KEY_SETTINGS_NAV_WIDTH,
    crate::prefs::KEY_SETTINGS_ADVANCED,
];

/// 가져올 파일의 크기 상한(설정 파일은 몇 백 바이트다 — 잘못 고른 큰 파일을 통째로 읽지 않는다).
const MAX_BYTES: u64 = 1024 * 1024;

/// 겹침의 상한(설정 키는 두 마디다).
const MAX_DEPTH: usize = 16;

/// 내보내는 항목들(표의 차례).
fn exported() -> impl Iterator<Item = &'static Entry> {
    registry::stored_entries().filter(|e| !STATE_KEYS.contains(&e.key))
}

/// 내보내는 항목의 수(알림에 쓴다).
pub(crate) fn exported_count() -> usize {
    exported().count()
}

/// 설정을 JSON 글로(기본값인 것도 모두 적는다 — 받는 쪽의 값이 무엇이든 같은 설정이 되게).
pub(crate) fn to_json(prefs: &Prefs) -> String {
    json_of(
        prefs,
        exported(),
        "Nexa Link window settings (ui.conf). Import with the Settings window or 'nexa-link-ui --import <file>'. Unknown keys are ignored.",
    )
}

/// 고쳐 쓰라고 내놓는 JSON(설정 창의 Edit JSON) — 내보내기와 같은 글이되 이 PC의 창 모양까지 모두 적는다
/// (형제 nexa-sql · nexa-dir3: 편집용은 전체 · 옮기는 파일은 창 모양을 뺀 것).
pub(crate) fn to_edit_json(prefs: &Prefs) -> String {
    json_of(
        prefs,
        registry::stored_entries(),
        "Nexa Link window settings, written from ui.conf for editing. While the Settings window is open, saving this file applies what changed. Unknown keys and values that are not accepted are skipped.",
    )
}

/// `ui.conf`의 설정을 고쳐 쓸 JSON 파일로 적는다(읽지 못하는 `ui.conf`는 오류 — 기본값을 내놓지 않는다).
///
/// 설정 폴더가 아직 없으면(한 번도 저장한 적 없는 새 홈) `Prefs::save`처럼 본인만 들어가는 폴더로 만든다.
/// 적은 글을 돌려준다 — 저장을 보는 쪽이 "편집기에서 무엇이 달라졌나"의 기준으로 쓴다([`read_json_since`]).
pub(crate) fn write_edit_json(prefs_path: &Path, file: &Path) -> Result<String, String> {
    let prefs = read_for_export(prefs_path)?;
    let text = to_edit_json(&prefs);
    if let Some(dir) = file.parent() {
        nlink_plat::platform::create_private_dir(dir)
            .map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(file, &text).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(text)
}

fn json_of(prefs: &Prefs, entries: impl Iterator<Item = &'static Entry>, comment: &str) -> String {
    let mut out = String::from("{\n");
    out.push_str(&format!("  \"_comment\": {},\n", quote(comment)));
    // 키의 첫 마디로 묶는다(지금은 모두 `ui`).
    let mut groups: Vec<(&str, Vec<(&str, String)>)> = Vec::new();
    for entry in entries {
        let (head, tail) = entry.key.split_once('.').unwrap_or(("", entry.key));
        let value = prefs
            .get(entry.key)
            .unwrap_or_else(|| entry.default.to_owned());
        let text = match entry.kind {
            Kind::Int { .. } => value,
            Kind::Bool => (value == "on").to_string(),
            _ => quote(&value),
        };
        match groups.iter_mut().find(|(name, _)| *name == head) {
            Some((_, items)) => items.push((tail, text)),
            None => groups.push((head, vec![(tail, text)])),
        }
    }
    for (g, (head, items)) in groups.iter().enumerate() {
        out.push_str(&format!("  {}: {{\n", quote(head)));
        for (i, (name, text)) in items.iter().enumerate() {
            let comma = if i + 1 < items.len() { "," } else { "" };
            out.push_str(&format!("    {}: {text}{comma}\n", quote(name)));
        }
        out.push_str(if g + 1 < groups.len() {
            "  },\n"
        } else {
            "  }\n"
        });
    }
    out.push_str("}\n");
    out
}

fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 가져오기의 결과.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Import {
    /// 값이 실제로 바뀌는 키와 새 값(파일에 적는 꼴).
    pub(crate) changed: Vec<(&'static str, String)>,
    /// 이 판이 모르는 키(건너뜀).
    pub(crate) unknown: Vec<String>,
    /// 받지 않는 값(키, 값 — 건너뜀).
    pub(crate) invalid: Vec<(String, String)>,
}

impl Import {
    /// 건너뛴 줄의 수.
    pub(crate) fn skipped(&self) -> usize {
        self.unknown.len() + self.invalid.len()
    }
}

/// JSON 글을 지금 설정과 견줘 무엇이 바뀌는지 낸다(순수 — 저장은 부르는 쪽이 한다). 글이 JSON이 아니면 까닭(영어).
pub(crate) fn read_json(prefs: &Prefs, text: &str) -> Result<Import, String> {
    Ok(import_of(prefs, flat_of(text)?))
}

/// 고쳐 쓰던 JSON이 저장됐을 때: `base`(마지막으로 적었거나 읽은 글)와 **달라진 줄만** 지금 설정과 견준다.
/// 편집용 파일에는 모든 키가 적혀 있어서, 통째로 견주면 그동안 창에서 바꾼 값이 파일의 옛 값으로 되돌아간다.
/// `base`가 JSON이 아니면(있을 수 없지만) 견줄 기준이 없으니 통째로 읽는다.
pub(crate) fn read_json_since(prefs: &Prefs, base: &str, text: &str) -> Result<Import, String> {
    let before = flat_of(base).unwrap_or_default();
    let mut flat = flat_of(text)?;
    flat.retain(|line| !before.contains(line));
    Ok(import_of(prefs, flat))
}

/// JSON 글을 `키 → 값`의 줄로 편다(묶음은 점으로 이은 키).
fn flat_of(text: &str) -> Result<Vec<(String, Json)>, String> {
    let root = Parser::new(text).document()?;
    let Json::Obj(_) = root else {
        return Err("not a settings file: the top level is not a JSON object".to_owned());
    };
    let mut flat = Vec::new();
    flatten("", root, &mut flat);
    Ok(flat)
}

fn import_of(prefs: &Prefs, flat: Vec<(String, Json)>) -> Import {
    let mut out = Import::default();
    for (key, value) in flat {
        // `_comment` 같은 안내는 어느 깊이에 있든 건너뛴다.
        if key.split('.').any(|part| part.starts_with('_')) {
            continue;
        }
        let Some(entry) = registry::find(&key).filter(|e| e.stored) else {
            out.unknown.push(key);
            continue;
        };
        let raw = match value {
            Json::Bool(on) => if on { "on" } else { "off" }.to_owned(),
            Json::Num(n) => n,
            Json::Str(s) => s.trim().to_owned(),
            Json::Null | Json::Arr | Json::Obj(_) => {
                out.invalid.push((key, "(not a single value)".to_owned()));
                continue;
            }
        };
        if registry::check(entry.key, &raw).is_err() {
            out.invalid.push((key, raw));
            continue;
        }
        if prefs.get(entry.key).as_deref() != Some(raw.as_str()) {
            out.changed.push((entry.key, raw));
        }
    }
    out
}

fn flatten(prefix: &str, value: Json, out: &mut Vec<(String, Json)>) {
    match value {
        Json::Obj(items) => {
            for (name, child) in items {
                let key = if prefix.is_empty() {
                    name
                } else {
                    format!("{prefix}.{name}")
                };
                flatten(&key, child, out);
            }
        }
        other => out.push((prefix.to_owned(), other)),
    }
}

/// 내보내려고 `ui.conf`를 읽는다 — 파일이 없으면 기본값이고, **있는데 읽지 못하면 오류**다(권한 · 깨진 글자):
/// 읽지 못한 설정 대신 기본값을 내보내고 잘 됐다고 하지 않는다.
fn read_for_export(prefs_path: &Path) -> Result<Prefs, String> {
    Prefs::read(prefs_path).map_err(|e| format!("cannot read {}: {e}", prefs_path.display()))
}

/// 내보낼 글(표준 출력용)과, `ui.conf`에서 쓰지 못한 줄들(그 항목은 기본값으로 나간다 — 부른 쪽이 알린다).
pub(crate) fn export_text(prefs_path: &Path) -> Result<(String, Vec<String>), String> {
    let prefs = read_for_export(prefs_path)?;
    Ok((to_json(&prefs), prefs.problems))
}

/// `ui.conf`의 설정을 `file`에 적는다 — 적은 항목 수와 `ui.conf`에서 쓰지 못한 줄들을 돌려준다.
/// `file`이 그 `ui.conf` 자신이면 거절한다(설정 파일이 JSON으로 덮인다). 그 밖에는 셸의 `>`와 같다:
/// 있는 파일은 덮어쓰고 연결 파일은 따라간다.
pub(crate) fn export_to(prefs_path: &Path, file: &Path) -> Result<(usize, Vec<String>), String> {
    if same_file(prefs_path, file) {
        return Err(format!(
            "{}: this is the window's own settings file; choose another file",
            file.display()
        ));
    }
    let prefs = read_for_export(prefs_path)?;
    Ok((write_json(&prefs, file)?, prefs.problems))
}

/// 두 경로가 같은 파일을 가리키는가 — 글자가 아니라 풀어 낸 경로로 본다(연결 파일 · `..` · 상대 경로).
/// 아직 없는 파일은 폴더를 풀어 이름을 붙여 본다. 풀 수 없으면 적힌 그대로 견준다.
fn same_file(a: &Path, b: &Path) -> bool {
    fn resolved(path: &Path) -> std::path::PathBuf {
        if let Ok(full) = path.canonicalize() {
            return full;
        }
        let dir = match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        };
        match (dir.canonicalize(), path.file_name()) {
            (Ok(dir), Some(name)) => dir.join(name),
            _ => path.to_path_buf(),
        }
    }
    resolved(a) == resolved(b)
}

/// 파일에서 온 글(키 · 값)을 터미널이나 창에 찍기 전에 무해하게 만든다 — 제어 문자(ESC · 줄바꿈 등)와 보이지
/// 않는 글자는 `\u{…}` 꼴로 바꾸고, 길면 자른다. 파일의 글은 이 함수를 거쳐서만 내보인다.
pub(crate) fn shown(text: &str) -> String {
    const MAX_CHARS: usize = 64;
    let mut out = String::new();
    for c in text.chars().take(MAX_CHARS) {
        match c {
            // 따옴표와 역빗금은 그대로 읽히게 둔다(해롭지 않다).
            '\'' | '"' | '\\' => out.push(c),
            _ => out.extend(c.escape_debug()),
        }
    }
    if text.chars().nth(MAX_CHARS).is_some() {
        out.push('\u{2026}');
    }
    out
}

/// 그 설정을 `file`에 적는다 — 적은 항목 수를 돌려준다(창은 지금 쥐고 있는 설정을 그대로 적는다).
pub(crate) fn write_json(prefs: &Prefs, file: &Path) -> Result<usize, String> {
    std::fs::write(file, to_json(prefs)).map_err(|e| format!("{}: {e}", file.display()))?;
    Ok(exported_count())
}

/// 설정 파일의 글을 읽는다(설정 파일이라기에는 너무 큰 것은 읽지 않는다).
pub(crate) fn read_file(file: &Path) -> Result<String, String> {
    let named = |e: std::io::Error| format!("{}: {e}", file.display());
    let size = std::fs::metadata(file).map_err(named)?.len();
    if size > MAX_BYTES {
        return Err(format!(
            "{}: too large to be a settings file",
            file.display()
        ));
    }
    std::fs::read_to_string(file).map_err(named)
}

/// `file`의 설정을 `ui.conf`에 들인다 — 바뀌는 키만 고쳐 저장한다(다른 줄 · 모르는 키는 그대로).
/// 저장한 설정과 무엇을 바꾸고 건너뛰었는지를 돌려준다.
pub(crate) fn import_from(prefs_path: &Path, file: &Path) -> Result<(Prefs, Import), String> {
    let text = read_file(file)?;
    let found = read_json(&Prefs::load(prefs_path), &text)
        .map_err(|e| format!("{}: {e}", file.display()))?;
    let pairs: Vec<(&str, &str)> = found
        .changed
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    let prefs = Prefs::update(prefs_path, &pairs)?;
    Ok((prefs, found))
}

/// 읽은 JSON(설정에 쓰는 만큼만 — 배열은 안을 보지 않는다).
#[derive(Debug, PartialEq, Eq)]
enum Json {
    Null,
    Bool(bool),
    /// 숫자는 적힌 글 그대로(정수인지는 항목 표가 본다).
    Num(String),
    Str(String),
    Arr,
    Obj(Vec<(String, Json)>),
}

struct Parser<'a> {
    rest: &'a str,
}

impl<'a> Parser<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            rest: text.trim_start_matches('\u{feff}'),
        }
    }

    fn document(mut self) -> Result<Json, String> {
        let value = self.value(0)?;
        self.space();
        if self.rest.is_empty() {
            Ok(value)
        } else {
            Err(self.bad("text after the end"))
        }
    }

    fn bad(&self, what: &str) -> String {
        format!("not valid JSON ({what})")
    }

    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }

    fn eat(&mut self, c: char) -> bool {
        match self.rest.strip_prefix(c) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn word(&mut self, word: &str, value: Json) -> Result<Json, String> {
        match self.rest.strip_prefix(word) {
            Some(rest) => {
                self.rest = rest;
                Ok(value)
            }
            None => Err(self.bad("an unknown word")),
        }
    }

    fn value(&mut self, depth: usize) -> Result<Json, String> {
        if depth > MAX_DEPTH {
            return Err(self.bad("nested too deep"));
        }
        self.space();
        match self.rest.chars().next() {
            Some('{') => self.object(depth),
            Some('[') => self.array(depth),
            Some('"') => self.string().map(Json::Str),
            Some('t') => self.word("true", Json::Bool(true)),
            Some('f') => self.word("false", Json::Bool(false)),
            Some('n') => self.word("null", Json::Null),
            Some(c) if c == '-' || c.is_ascii_digit() => {
                let end = self
                    .rest
                    .find(|c: char| {
                        !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E'))
                    })
                    .unwrap_or(self.rest.len());
                let (number, rest) = self.rest.split_at(end);
                self.rest = rest;
                Ok(Json::Num(number.to_owned()))
            }
            _ => Err(self.bad("a value is missing")),
        }
    }

    fn object(&mut self, depth: usize) -> Result<Json, String> {
        self.eat('{');
        let mut items = Vec::new();
        self.space();
        if self.eat('}') {
            return Ok(Json::Obj(items));
        }
        loop {
            self.space();
            let name = self.string()?;
            self.space();
            if !self.eat(':') {
                return Err(self.bad("':' is missing"));
            }
            items.push((name, self.value(depth + 1)?));
            self.space();
            if self.eat('}') {
                return Ok(Json::Obj(items));
            }
            if !self.eat(',') {
                return Err(self.bad("',' or '}' is missing"));
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Json, String> {
        self.eat('[');
        self.space();
        if self.eat(']') {
            return Ok(Json::Arr);
        }
        loop {
            self.value(depth + 1)?;
            self.space();
            if self.eat(']') {
                return Ok(Json::Arr);
            }
            if !self.eat(',') {
                return Err(self.bad("',' or ']' is missing"));
            }
        }
    }

    fn string(&mut self) -> Result<String, String> {
        if !self.eat('"') {
            return Err(self.bad("a quoted name or text is missing"));
        }
        let mut out = String::new();
        let mut chars = self.rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    self.rest = &self.rest[i + 1..];
                    return Ok(out);
                }
                '\\' => match chars.next().map(|(_, c)| c) {
                    Some('n') => out.push('\n'),
                    Some('t') => out.push('\t'),
                    Some('r') => out.push('\r'),
                    Some('b') => out.push('\u{8}'),
                    Some('f') => out.push('\u{c}'),
                    Some('u') => {
                        let hex: String = chars.by_ref().take(4).map(|(_, c)| c).collect();
                        let code = u32::from_str_radix(&hex, 16)
                            .ok()
                            .filter(|_| hex.len() == 4)
                            .ok_or_else(|| self.bad("a bad \\u escape"))?;
                        // 짝을 이루는 문자(surrogate)는 설정 값에 쓰이지 않는다 — 대체 문자로 둔다.
                        out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                    }
                    Some(c @ ('"' | '\\' | '/')) => out.push(c),
                    _ => return Err(self.bad("a bad escape")),
                },
                c => out.push(c),
            }
        }
        Err(self.bad("text is not closed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("nlink-ui-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temporary folder");
        dir
    }

    #[test]
    fn what_was_exported_comes_back_as_the_same_settings() {
        let mut prefs = Prefs::default();
        for (key, value) in [
            ("ui.theme", "dark"),
            ("ui.lang", "ko"),
            ("ui.confirm_ms", "5000"),
            ("ui.dock_icon", "off"),
            ("ui.scrollbars", "always"),
            ("ui.settings_nav_width", "300"),
        ] {
            prefs.set(key, value).expect(key);
        }
        let text = to_json(&prefs);
        // 겹친 꼴 · 숫자와 켬/끔은 JSON의 값으로 · 이 PC의 창 모양은 싣지 않는다.
        assert!(text.contains("\"ui\": {"), "{text}");
        assert!(text.contains("\"theme\": \"dark\""), "{text}");
        assert!(text.contains("\"confirm_ms\": 5000"), "{text}");
        assert!(text.contains("\"dock_icon\": false"), "{text}");
        assert!(!text.contains("settings_nav_width"), "{text}");
        // 터널의 설정과 비밀은 어디에도 없다.
        assert!(!text.contains("net.") && !text.contains("relay") && !text.contains("token"));
        // 같은 설정으로 다시 읽으면 바뀌는 것이 없고, 기본값에서 읽으면 바꾼 것만 나온다.
        assert_eq!(read_json(&prefs, &text), Ok(Import::default()));
        let found = read_json(&Prefs::default(), &text).expect("read");
        let mut keys: Vec<&str> = found.changed.iter().map(|(k, _)| *k).collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "ui.confirm_ms",
                "ui.dock_icon",
                "ui.lang",
                "ui.scrollbars",
                "ui.theme"
            ]
        );
        assert_eq!(found.skipped(), 0);
        let mut back = Prefs::default();
        for (key, value) in &found.changed {
            back.set(key, value).expect(key);
        }
        back.set("ui.settings_nav_width", "300").expect("width");
        assert_eq!(back.serialize(), prefs.serialize());
        // 내보낸 항목의 수 = 표에서 저장되는 항목 − 창 모양.
        assert_eq!(
            exported_count(),
            registry::stored_entries().count() - STATE_KEYS.len()
        );
    }

    #[test]
    fn unknown_keys_and_bad_values_are_skipped_and_counted() {
        let text = r#"{
            "_comment": "x",
            "ui": {
                "_note": "ignored",
                "theme": "dark",
                "confirm_ms": 5,
                "lang": ["ko"],
                "future_key": 1,
                "transparency": "20",
                "dock_icon": "maybe"
            },
            "net": { "relay_token": "s3cret", "relay": "https://relay.example" }
        }"#;
        let found = read_json(&Prefs::default(), text).expect("read");
        assert_eq!(
            found.changed,
            vec![
                ("ui.theme", "dark".to_owned()),
                ("ui.transparency", "20".to_owned())
            ]
        );
        // 터널의 키는 이 파일이 다루는 것이 아니다 — 모르는 키로 건너뛴다(값을 어디에도 적지 않는다).
        assert_eq!(
            found.unknown,
            ["ui.future_key", "net.relay_token", "net.relay"]
        );
        let bad: Vec<&str> = found.invalid.iter().map(|(k, _)| k.as_str()).collect();
        assert_eq!(bad, ["ui.confirm_ms", "ui.lang", "ui.dock_icon"]);
        assert_eq!(found.skipped(), 6);
        // JSON이 아닌 글 · 객체가 아닌 글은 까닭을 댄다(무엇도 바꾸지 않는다).
        for text in [
            "",
            "ui.theme=dark",
            "[1]",
            "{\"ui\": {\"theme\": \"dark\"",
            "{} x",
        ] {
            assert!(read_json(&Prefs::default(), text).is_err(), "{text}");
        }
    }

    #[test]
    fn files_are_written_and_read_and_a_path_that_cannot_be_used_says_so() {
        let dir = folder("portable");
        let conf = dir.join("ui.conf");
        let out = dir.join("exported.json");
        Prefs::update(&conf, &[("ui.theme", "dark"), ("ui.flash_ms", "900")]).expect("conf");
        assert_eq!(export_to(&conf, &out), Ok((exported_count(), Vec::new())));
        // 다른 설정 폴더로 들인다 — 바뀐 것만 적히고, 거기 있던 다른 값은 그대로다.
        let other = dir.join("other").join("ui.conf");
        Prefs::update(
            &other,
            &[("ui.lang", "ko"), ("ui.settings_nav_width", "260")],
        )
        .expect("other");
        let (prefs, found) = import_from(&other, &out).expect("import");
        assert_eq!(found.changed.len(), 3, "{:?}", found.changed);
        assert_eq!(prefs.get("ui.theme").as_deref(), Some("dark"));
        assert_eq!(prefs.get("ui.flash_ms").as_deref(), Some("900"));
        // 내보낸 파일에는 기본값도 적혀 있다 — 받는 쪽의 언어는 기본값으로 돌아간다. 창 모양은 그대로다.
        assert_eq!(prefs.get("ui.lang").as_deref(), Some("system"));
        assert_eq!(prefs.get("ui.settings_nav_width").as_deref(), Some("260"));
        let saved = std::fs::read_to_string(&other).expect("saved");
        assert!(saved.contains("ui.theme=dark") && saved.contains("ui.settings_nav_width=260"));
        // 쓸 수 없는 경로 · 없는 파일 · JSON이 아닌 파일.
        let nowhere = dir.join("no-such-folder").join("x.json");
        assert!(export_to(&conf, &nowhere).is_err());
        assert!(import_from(&conf, &nowhere).is_err());
        let junk = dir.join("junk.json");
        std::fs::write(&junk, "not json").expect("junk");
        let why = import_from(&conf, &junk).expect_err("junk");
        assert!(
            why.contains("junk.json") && why.contains("not valid JSON"),
            "{why}"
        );
        assert_eq!(Prefs::load(&conf).get("ui.theme").as_deref(), Some("dark"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_file_written_for_editing_holds_every_setting_and_reads_back_the_same() {
        let dir = folder("edit-json");
        let conf = dir.join("ui.conf");
        Prefs::update(
            &conf,
            &[("ui.theme", "dark"), ("ui.settings_nav_width", "260")],
        )
        .expect("conf");
        let file = conf.with_extension("json");
        assert_eq!(file, dir.join("ui.json"));
        let written = write_edit_json(&conf, &file).expect("write");
        let text = std::fs::read_to_string(&file).expect("json");
        assert_eq!(written, text, "the watcher's base is what is on the disk");
        // 옮기는 파일에서는 빠지는 이 PC의 창 모양도 고쳐 쓸 수 있게 들어 있다.
        assert!(
            text.contains("\"settings_nav_width\": 260") && text.contains("\"theme\": \"dark\"")
        );
        assert!(!to_json(&Prefs::load(&conf)).contains("settings_nav_width"));
        for entry in registry::stored_entries() {
            let name = entry.key.trim_start_matches("ui.");
            assert!(text.contains(&format!("\"{name}\":")), "{}", entry.key);
        }
        // 그대로 다시 읽으면 바뀌는 것이 없고, 고친 줄만 바뀐 것으로 나온다.
        let prefs = Prefs::load(&conf);
        let same = read_json(&prefs, &text).expect("same");
        assert!(same.changed.is_empty() && same.skipped() == 0, "{same:?}");
        let edited = text.replace("\"theme\": \"dark\"", "\"theme\": \"light\"");
        let found = read_json(&prefs, &edited).expect("edited");
        assert_eq!(found.changed, [("ui.theme", "light".to_owned())]);
        // 읽지 못하는 설정 파일에서는 적지 않는다.
        let broken = dir.join("broken.conf");
        std::fs::write(&broken, [0xff_u8, 0xfe]).expect("bytes");
        assert!(write_edit_json(&broken, &dir.join("broken.json")).is_err());
        assert!(!dir.join("broken.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 편집기에서 저장한 것은 **편집기에서 달라진 줄만** 들인다 — 그동안 창에서 바꾼 값은 살아남는다.
    #[test]
    fn saving_the_edited_file_keeps_what_the_window_changed_meanwhile() {
        let dir = folder("edit-since");
        let conf = dir.join("ui.conf");
        Prefs::update(&conf, &[("ui.theme", "dark")]).expect("conf");
        let file = conf.with_extension("json");
        let base = write_edit_json(&conf, &file).expect("write");
        // 창에서 테마를 바꾼다(파일의 JSON에는 아직 옛 값 dark가 적혀 있다).
        let prefs = Prefs::update(&conf, &[("ui.theme", "light")]).expect("window");
        // 편집기에서는 다른 키만 고쳐 저장한다.
        let edited = base.replace("\"confirm_ms\": 3000", "\"confirm_ms\": 1500");
        assert_ne!(edited, base, "the fixture edits a line");
        let found = read_json_since(&prefs, &base, &edited).expect("since");
        assert_eq!(found.changed, [("ui.confirm_ms", "1500".to_owned())]);
        // 통째로 견주면 테마가 되돌아간다 — 그래서 달라진 줄만 본다.
        let whole = read_json(&prefs, &edited).expect("whole");
        assert!(whole.changed.contains(&("ui.theme", "dark".to_owned())));
        // 편집기에서 바로 그 키를 고쳤으면 그것은 들인다 · 건너뛴 것도 달라진 줄에서만 센다.
        let both = edited
            .replace("\"theme\": \"dark\"", "\"theme\": \"system\"")
            .replacen('{', "{ \"nope\": 1,", 1);
        let found = read_json_since(&prefs, &edited, &both).expect("both");
        assert_eq!(found.changed, [("ui.theme", "system".to_owned())]);
        assert_eq!(found.unknown, ["nope"]);
        // 견줄 상대는 파일의 설정이다: 창이 저장하지 못한 값(메모리에만 1500)을 쥐고 있어도, 파일(3000)과
        // 견주면 같은 글을 다시 들일 때 그 줄이 또 나온다 — 메모리와 견주면 비어서 끝내 저장되지 않는다.
        let mut memory = prefs.clone();
        memory.set("ui.confirm_ms", "1500").expect("memory");
        assert!(read_json_since(&memory, &base, &edited)
            .expect("memory")
            .changed
            .is_empty());
        let again = read_json_since(&prefs, &base, &edited).expect("disk");
        assert_eq!(again.changed, [("ui.confirm_ms", "1500".to_owned())]);
        // 기준이 JSON이 아니면 통째로 읽는다.
        let found = read_json_since(&prefs, "", &edited).expect("no base");
        assert_eq!(found.changed.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 설정 폴더가 아직 없어도 편집용 파일을 적는다(폴더는 본인만 들어가게 만든다).
    #[test]
    fn the_file_for_editing_is_written_into_a_folder_that_does_not_exist_yet() {
        let dir = folder("edit-fresh");
        let home = dir.join("not-yet");
        let conf = home.join("ui.conf");
        assert!(!home.exists());
        write_edit_json(&conf, &conf.with_extension("json")).expect("write");
        assert!(home.join("ui.json").is_file() && !conf.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&home).expect("dir").permissions().mode();
            assert_eq!(mode & 0o077, 0, "{mode:o}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exporting_refuses_the_settings_file_itself_and_a_file_it_cannot_read() {
        let dir = folder("export-guard");
        let conf = dir.join("ui.conf");
        Prefs::update(&conf, &[("ui.theme", "dark")]).expect("conf");
        let before = std::fs::read_to_string(&conf).expect("conf");
        // 설정 파일 자신 — 적힌 글자가 달라도(`..` · 연결 파일) 같은 파일이면 거절하고, 파일은 그대로다.
        std::fs::create_dir_all(dir.join("sub")).expect("sub");
        let roundabout = dir.join("sub").join("..").join("ui.conf");
        for target in [conf.clone(), roundabout] {
            let why = export_to(&conf, &target).expect_err("itself");
            assert!(why.contains("own settings file"), "{why}");
        }
        #[cfg(unix)]
        {
            let link = dir.join("link.json");
            std::os::unix::fs::symlink(&conf, &link).expect("link");
            assert!(export_to(&conf, &link).is_err());
        }
        assert_eq!(std::fs::read_to_string(&conf).expect("conf"), before);
        // 아직 없는 설정 파일의 자리도 같다(거기에 JSON을 적으면 설정 파일이 깨진 채 생긴다).
        let fresh = dir.join("fresh").join("ui.conf");
        std::fs::create_dir_all(dir.join("fresh")).expect("fresh");
        assert!(export_to(&fresh, &dir.join("fresh").join(".").join("ui.conf")).is_err());
        assert!(!fresh.exists());
        // 다른 파일은 덮어쓴다.
        let out = dir.join("out.json");
        std::fs::write(&out, "old").expect("old");
        assert!(export_to(&conf, &out).is_ok());
        assert!(std::fs::read_to_string(&out)
            .expect("out")
            .contains("\"theme\": \"dark\""));

        // 읽지 못하는 설정 파일(깨진 글자) — 기본값을 내보내지 않고 오류다. 파일도 화면 글도 나오지 않는다.
        let broken = dir.join("broken").join("ui.conf");
        std::fs::create_dir_all(dir.join("broken")).expect("broken");
        std::fs::write(&broken, [0xff_u8, 0xfe, b'\n']).expect("bytes");
        let target = dir.join("from-broken.json");
        let why = export_to(&broken, &target).expect_err("broken");
        assert!(why.contains("cannot read"), "{why}");
        assert!(!target.exists());
        assert!(export_text(&broken).is_err());
        // 읽히지만 틀린 값이 있는 줄 — 내보내되(그 항목은 기본값) 그 줄을 돌려준다.
        let odd = dir.join("odd").join("ui.conf");
        std::fs::create_dir_all(dir.join("odd")).expect("odd");
        std::fs::write(&odd, "ui.theme=purple\nui.flash_ms=900\n").expect("odd");
        let (text, problems) = export_text(&odd).expect("odd");
        assert!(text.contains("\"flash_ms\": 900") && text.contains("\"theme\": \"system\""));
        assert_eq!(problems.len(), 1, "{problems:?}");
        assert!(problems[0].contains("purple"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_from_a_file_is_made_harmless_and_cut_before_it_is_shown() {
        // 터미널을 움직이는 글자 · 줄바꿈 · 글 방향을 뒤집는 글자는 글자 그대로 나가지 않는다.
        let shown_text = shown("ui.\u{1b}[2J\u{7}evil\nnext\u{202e}");
        assert!(!shown_text.chars().any(char::is_control), "{shown_text:?}");
        assert!(!shown_text.contains('\u{202e}'));
        assert!(shown_text.starts_with("ui.\\u{1b}[2J"), "{shown_text}");
        // 보통 글은 그대로다(한글 · 따옴표 · 역빗금 포함).
        assert_eq!(shown("ui.theme"), "ui.theme");
        assert_eq!(shown("it's \"한글\" C:\\x"), "it's \"한글\" C:\\x");
        // 길면 자르고 줄임표를 붙인다.
        let long = shown(&"k".repeat(500));
        assert_eq!(long.chars().count(), 65);
        assert!(long.ends_with('\u{2026}'));
        // 가져온 파일의 모르는 키가 그런 글이어도 결과에는 그대로 실려 온다 — 찍는 쪽이 이 함수를 거친다.
        let found =
            read_json(&Prefs::default(), "{\"ui\": {\"\\u001b[31mred\": 1}}").expect("read");
        assert_eq!(found.unknown.len(), 1);
        assert!(!shown(&found.unknown[0]).contains('\u{1b}'));
    }
}
