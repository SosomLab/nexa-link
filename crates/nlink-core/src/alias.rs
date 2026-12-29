//! 기기 별칭 — 긴 기기 ID 대신 치는 이름. **이 PC 안에서만** 쓰는 이름표다.
//!
//! 기기 ID(공개키 전체)가 신원이고, 그것은 바뀌지 않는다. 별칭과 ID 앞부분은 명령을 받는 입구에서 전체 ID로
//! 풀리고([`resolve`]), 그 뒤의 송신 · 수신 · 허용 판정 · 저장 · 기록은 늘 전체 ID로만 한다(사용자 확정 2026-12-29).
//! 그래서 이 모듈에는 "풀기"만 있고, 판정이나 전송에 별칭을 받는 함수는 어디에도 두지 않는다.
//!
//! 치는 말은 셋 가운데 하나다:
//! - **전체 ID** — 그대로 쓴다. 처음 보는 기기는 이것으로만 가리킬 수 있다.
//! - **붙인 이름** — 별칭 파일(`alias <이름> <기기 ID>`)에 있는 이름.
//! - **ID의 앞부분** — 이름을 붙이지 않은 기기의 기본 별칭. 이 PC가 이미 아는 기기(허용 목록 · 나가는 연결 ·
//!   별칭 파일) 가운데 하나에만 맞을 때 그 기기다. 둘 이상에 맞으면 고르지 않고 거절한다.
//!
//! 앞부분만으로 모르는 기기를 찾지는 않는다 — 앞 몇 글자가 같은 키는 일부러 만들 수 있다(8글자 = 40비트).
//! 아는 기기 안에서만 푸는 한 그런 키는 사용자가 직접 허용하지 않는 이상 후보가 되지 못하고, 후보가 되면
//! 둘이 겹쳐 거절된다.

use core::fmt;
use core::str::FromStr;
use std::collections::{BTreeMap, BTreeSet};

use crate::id::{PeerId, PeerIdError};

/// 이름의 최대 글자 수.
pub const MAX_NAME_LEN: usize = 32;
/// 별칭 파일에 둘 수 있는 이름 수.
pub const MAX_ALIASES: usize = 256;
/// ID 앞부분으로 칠 때의 최소 글자 수(`nl` 포함). 더 짧으면 오타 하나가 다른 기기를 가리키기 쉽다.
pub const MIN_PREFIX_LEN: usize = 6;
/// 전체 ID의 글자 수(`nl` + 55).
const FULL_ID_LEN: usize = 57;

/// 기기 ID의 앞부분처럼 생겼는가 — `nl`로 시작하고 나머지가 ID에 쓰는 글자(a~z · 2~7)뿐이다.
/// 이렇게 생긴 말은 이름이 될 수 없다(이름과 ID 앞부분이 헷갈리지 않게).
fn id_shaped(word: &str) -> bool {
    word.strip_prefix("nl").is_some_and(|rest| {
        rest.chars()
            .all(|c| c.is_ascii_lowercase() || ('2'..='7').contains(&c))
    })
}

/// 이름을 받지 못한 이유.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NameError {
    /// 비었거나 너무 길다.
    BadLength,
    /// 영어 소문자로 시작하지 않는다.
    BadStart,
    /// 영어 소문자 · 숫자 · `-` 밖의 글자, 또는 `-`로 끝난다.
    BadChar,
    /// 기기 ID의 앞부분처럼 생겼다.
    LooksLikeId,
    /// 이름이 이미 [`MAX_ALIASES`]개다(이름 자체는 멀쩡하다).
    TooMany,
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadLength => write!(f, "a name has 1 to {MAX_NAME_LEN} characters"),
            Self::BadStart => f.write_str("a name starts with a letter (a-z)"),
            Self::BadChar => {
                f.write_str("a name has only a-z, 0-9 and '-', and does not end with '-'")
            }
            Self::TooMany => write!(f, "there are already {MAX_ALIASES} names; remove one first"),
            Self::LooksLikeId => f.write_str(
                "a name must not look like the start of a device ID (\"nl\" followed by ID characters)",
            ),
        }
    }
}

impl std::error::Error for NameError {}

/// 이름으로 쓸 수 있는가(소문자로 바꾼 뒤의 말을 본다).
pub fn check_name(name: &str) -> Result<(), NameError> {
    if name.is_empty() || name.len() > MAX_NAME_LEN {
        return Err(NameError::BadLength);
    }
    if !name.starts_with(|c: char| c.is_ascii_lowercase()) {
        return Err(NameError::BadStart);
    }
    let fine = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
    if !name.chars().all(fine) || name.ends_with('-') {
        return Err(NameError::BadChar);
    }
    if id_shaped(name) {
        return Err(NameError::LooksLikeId);
    }
    Ok(())
}

/// 명령줄에서 기기를 가리킨 말 — 전체 ID이거나, 아직 풀지 않은 말(이름 또는 ID 앞부분).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerRef {
    /// 전체 ID.
    Id(PeerId),
    /// 이름 또는 ID 앞부분(소문자). [`resolve`]로 푼다.
    Word(String),
}

/// 기기를 가리키는 말로 읽지 못한 이유.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeerRefError {
    /// 전체 ID 길이인데 ID로 읽히지 않는다(오타).
    Id(PeerIdError),
    /// ID도, 이름도, ID 앞부분도 아니다.
    Neither,
}

impl fmt::Display for PeerRefError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(e) => e.fmt(f),
            Self::Neither => f.write_str("not a device ID, a name, or the start of a device ID"),
        }
    }
}

impl std::error::Error for PeerRefError {}

impl FromStr for PeerRef {
    type Err = PeerRefError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let id_error = match s.parse::<PeerId>() {
            Ok(id) => return Ok(Self::Id(id)),
            Err(e) => e,
        };
        let word = s.trim().to_ascii_lowercase();
        if id_shaped(&word) {
            // 전체 길이를 다 쳤는데 읽히지 않으면 오타다 — 앞부분으로 넘겨 다른 기기에 맞추지 않는다.
            if word.len() >= FULL_ID_LEN {
                return Err(PeerRefError::Id(id_error));
            }
            return Ok(Self::Word(word));
        }
        match check_name(&word) {
            Ok(()) => Ok(Self::Word(word)),
            // 하이픈 · 공백을 섞어 친 전체 ID의 오타는 그 까닭을 말해 준다.
            Err(_) if word.starts_with("nl") => Err(PeerRefError::Id(id_error)),
            Err(_) => Err(PeerRefError::Neither),
        }
    }
}

impl fmt::Display for PeerRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Id(id) => id.fmt(f),
            Self::Word(word) => f.write_str(word),
        }
    }
}

/// 말을 전체 ID로 풀지 못한 이유.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ResolveError {
    /// 그 이름을 붙인 기기가 없다.
    UnknownName(String),
    /// 그 앞부분으로 시작하는, 이 PC가 아는 기기가 없다.
    UnknownPrefix(String),
    /// 앞부분이 너무 짧다.
    TooShort(String),
    /// 앞부분이 아는 기기 여럿에 맞는다.
    Ambiguous(String, usize),
}

impl fmt::Display for ResolveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownName(name) => write!(
                f,
                "no device is named \"{name}\" on this PC (see 'nexa-link aliases')"
            ),
            Self::UnknownPrefix(word) => write!(
                f,
                "no device this PC knows starts with \"{word}\" (give the whole device ID once)"
            ),
            Self::TooShort(word) => write!(
                f,
                "\"{word}\" is too short: type at least {MIN_PREFIX_LEN} characters of the device ID"
            ),
            Self::Ambiguous(word, count) => write!(
                f,
                "\"{word}\" matches {count} devices this PC knows: type more of the device ID"
            ),
        }
    }
}

impl std::error::Error for ResolveError {}

/// 별칭 파일의 글을 읽지 못한 이유(몇째 줄인지와 함께).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AliasParseError {
    /// 1부터 세는 줄 번호.
    pub line: usize,
    /// 까닭.
    pub reason: String,
}

impl fmt::Display for AliasParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.reason)
    }
}

impl std::error::Error for AliasParseError {}

/// 이름 → 전체 ID. 한 이름은 한 기기만 가리킨다(한 기기에 이름이 여럿인 것은 된다).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Aliases(BTreeMap<String, PeerId>);

impl Aliases {
    /// 빈 목록.
    pub fn new() -> Self {
        Self::default()
    }

    /// 글에서 읽는다 — 한 줄에 `alias <이름> <기기 ID>` · `#` 뒤는 주석. 한 줄이라도 틀리면 통째로 거부한다
    /// (반쯤 읽힌 목록으로 이름을 풀면 같은 이름이 다른 기기를 가리킬 수 있다).
    pub fn parse(text: &str) -> Result<Self, AliasParseError> {
        let mut out = Self::new();
        for (index, raw) in text.lines().enumerate() {
            let bad = |reason: String| AliasParseError {
                line: index + 1,
                reason,
            };
            let line = raw.split('#').next().unwrap_or("").trim();
            if line.is_empty() {
                continue;
            }
            let mut words = line.split_whitespace();
            let (Some("alias"), Some(name), Some(id), None) =
                (words.next(), words.next(), words.next(), words.next())
            else {
                return Err(bad("expected: alias <name> <device-id>".to_owned()));
            };
            check_name(name).map_err(|e| bad(e.to_string()))?;
            let id = id.parse::<PeerId>().map_err(|e| bad(e.to_string()))?;
            if out.0.insert(name.to_owned(), id).is_some() {
                return Err(bad(format!("the name \"{name}\" is there twice")));
            }
            if out.0.len() > MAX_ALIASES {
                return Err(bad(format!("more than {MAX_ALIASES} names")));
            }
        }
        Ok(out)
    }

    /// 파일에 쓸 글(이름순).
    pub fn to_text(&self) -> String {
        self.0
            .iter()
            .map(|(name, id)| format!("alias {name} {id}\n"))
            .collect()
    }

    /// 이름을 붙인다 — 같은 이름이 있으면 바꾼다. 돌려주는 값 = 그 이름이 앞서 가리키던 기기.
    pub fn set(&mut self, name: &str, id: PeerId) -> Result<Option<PeerId>, NameError> {
        check_name(name)?;
        if !self.0.contains_key(name) && self.0.len() >= MAX_ALIASES {
            return Err(NameError::TooMany);
        }
        Ok(self.0.insert(name.to_owned(), id))
    }

    /// 이름을 뗀다 — 돌려주는 값 = 그 이름이 가리키던 기기.
    pub fn remove(&mut self, name: &str) -> Option<PeerId> {
        self.0.remove(name)
    }

    /// 그 이름의 기기.
    pub fn get(&self, name: &str) -> Option<PeerId> {
        self.0.get(name).copied()
    }

    /// 그 기기에 붙인 이름(여럿이면 이름순 첫째) — 보여 줄 때만 쓴다.
    pub fn name_of(&self, id: &PeerId) -> Option<&str> {
        self.0
            .iter()
            .find(|(_, v)| *v == id)
            .map(|(name, _)| name.as_str())
    }

    /// 화면에 보일 글 — 이름이 있으면 `이름 (ID 앞부분…)`, 없으면 전체 ID. **보여 줄 때만** 쓴다:
    /// 이 글은 어디에도 다시 넣지 않는다(명령은 전체 ID로 나간다).
    pub fn shown(&self, id: &PeerId) -> String {
        match self.name_of(id) {
            Some(name) => format!("{name} ({}…)", id.short()),
            None => id.to_string(),
        }
    }

    /// 이름과 기기(이름순).
    pub fn iter(&self) -> impl Iterator<Item = (&str, &PeerId)> {
        self.0.iter().map(|(name, id)| (name.as_str(), id))
    }

    /// 이름이 하나도 없는가.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// 가리킨 말을 전체 ID로 푼다. `known` = 이 PC가 이미 아는 기기(허용 목록 · 나가는 연결) — 별칭 파일의
/// 기기는 스스로 더한다. 전체 ID는 아는 기기가 아니어도 그대로 돌려준다.
pub fn resolve(
    peer: &PeerRef,
    aliases: &Aliases,
    known: impl IntoIterator<Item = PeerId>,
) -> Result<PeerId, ResolveError> {
    let word = match peer {
        PeerRef::Id(id) => return Ok(*id),
        PeerRef::Word(word) => word,
    };
    if let Some(id) = aliases.get(word) {
        return Ok(id);
    }
    if !id_shaped(word) {
        return Err(ResolveError::UnknownName(word.clone()));
    }
    if word.len() < MIN_PREFIX_LEN {
        return Err(ResolveError::TooShort(word.clone()));
    }
    let matches: BTreeSet<PeerId> = known
        .into_iter()
        .chain(aliases.0.values().copied())
        .filter(|id| id.to_string().starts_with(word.as_str()))
        .collect();
    let mut found = matches.iter();
    match (found.next(), matches.len()) {
        (Some(id), 1) => Ok(*id),
        (None, _) => Err(ResolveError::UnknownPrefix(word.clone())),
        (_, count) => Err(ResolveError::Ambiguous(word.clone(), count)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(b: u8) -> PeerId {
        PeerId::from_bytes([b; 32])
    }

    /// 앞 `n`글자가 `id(1)`과 같고 그 뒤가 다른 기기 — 앞부분이 겹치는 둘을 만든다.
    fn twin_of_one() -> PeerId {
        let mut bytes = [1u8; 32];
        bytes[31] = 2;
        PeerId::from_bytes(bytes)
    }

    #[test]
    fn a_name_is_lowercase_letters_digits_and_hyphens_and_never_looks_like_an_id() {
        for good in [
            "office", "home-pc", "a", "yoga2", "n", "nl-pc", "nl1", "nlab8",
        ] {
            assert_eq!(check_name(good), Ok(()), "{good}");
        }
        assert_eq!(check_name(""), Err(NameError::BadLength));
        assert_eq!(check_name(&"a".repeat(33)), Err(NameError::BadLength));
        assert_eq!(check_name("2pc"), Err(NameError::BadStart));
        assert_eq!(check_name("-pc"), Err(NameError::BadStart));
        assert_eq!(check_name("Office"), Err(NameError::BadStart));
        assert_eq!(check_name("my pc"), Err(NameError::BadChar));
        assert_eq!(check_name("pc-"), Err(NameError::BadChar));
        assert_eq!(check_name("pc_1"), Err(NameError::BadChar));
        // ID 앞부분처럼 생긴 말: `nl` + ID 글자(a~z · 2~7)뿐.
        for id_like in ["nl", "nlab", "nlgaxg5d", "nlab27"] {
            assert_eq!(
                check_name(id_like),
                Err(NameError::LooksLikeId),
                "{id_like}"
            );
        }
    }

    #[test]
    fn a_typed_word_is_a_whole_id_a_name_or_the_start_of_an_id() {
        let whole = id(7).to_string();
        assert_eq!(whole.parse::<PeerRef>(), Ok(PeerRef::Id(id(7))));
        // 전체 ID는 지금처럼 대소문자 · 공백 · 하이픈을 너그럽게 받는다.
        let spaced = format!("{}-{}", whole[..10].to_uppercase(), &whole[10..]);
        assert_eq!(spaced.parse::<PeerRef>(), Ok(PeerRef::Id(id(7))));
        assert_eq!(
            "Office".parse::<PeerRef>(),
            Ok(PeerRef::Word("office".to_owned()))
        );
        assert_eq!(
            whole[..10].parse::<PeerRef>(),
            Ok(PeerRef::Word(whole[..10].to_owned()))
        );
        // 다 쳤는데 틀린 전체 ID는 오타다 — 앞부분으로 넘기지 않는다.
        let mut typo = whole.clone();
        let last = if typo.ends_with('a') { 'b' } else { 'a' };
        typo.pop();
        typo.push(last);
        assert!(matches!(
            typo.parse::<PeerRef>(),
            Err(PeerRefError::Id(PeerIdError::BadChecksum))
        ));
        assert!(matches!(
            format!("{whole}a").parse::<PeerRef>(),
            Err(PeerRefError::Id(_))
        ));
        assert_eq!("my pc!".parse::<PeerRef>(), Err(PeerRefError::Neither));
        assert_eq!("".parse::<PeerRef>(), Err(PeerRefError::Neither));
        // `nl`로 시작하지만 ID 글자가 아닌 것이 섞인 말(0 · 1 · 8 · 9)은 이름으로 읽힌다.
        assert_eq!(
            "nl-pc".parse::<PeerRef>(),
            Ok(PeerRef::Word("nl-pc".to_owned()))
        );
    }

    #[test]
    fn a_whole_id_resolves_to_itself_even_when_this_pc_does_not_know_it() {
        assert_eq!(resolve(&PeerRef::Id(id(9)), &Aliases::new(), []), Ok(id(9)));
    }

    #[test]
    fn a_name_resolves_to_the_whole_id_it_was_given() {
        let mut aliases = Aliases::new();
        assert_eq!(aliases.set("office", id(1)), Ok(None));
        let word = PeerRef::Word("office".to_owned());
        assert_eq!(resolve(&word, &aliases, []), Ok(id(1)));
        // 같은 이름을 다시 붙이면 바뀌고, 앞서 가리키던 기기를 알려 준다.
        assert_eq!(aliases.set("office", id(2)), Ok(Some(id(1))));
        assert_eq!(resolve(&word, &aliases, []), Ok(id(2)));
        assert_eq!(aliases.remove("office"), Some(id(2)));
        assert_eq!(
            resolve(&word, &aliases, []),
            Err(ResolveError::UnknownName("office".to_owned()))
        );
        assert_eq!(aliases.set("nlab", id(1)), Err(NameError::LooksLikeId));
        // 가득 차면 새 이름은 받지 않고(까닭을 바로 말한다) 있는 이름은 바꿀 수 있다.
        let mut full = Aliases::new();
        for n in 0..MAX_ALIASES {
            assert_eq!(full.set(&format!("pc{n}"), id(1)), Ok(None));
        }
        assert_eq!(full.set("one-more", id(1)), Err(NameError::TooMany));
        assert_eq!(full.set("pc0", id(2)), Ok(Some(id(1))));
    }

    #[test]
    fn the_start_of_an_id_resolves_only_among_known_devices_and_only_when_it_is_the_only_match() {
        let one = id(1).to_string();
        let short = PeerRef::Word(one[..10].to_owned());
        // 모르는 기기는 앞부분으로 찾지 않는다.
        assert_eq!(
            resolve(&short, &Aliases::new(), [id(2)]),
            Err(ResolveError::UnknownPrefix(one[..10].to_owned()))
        );
        // 아는 기기 하나에만 맞으면 그 기기의 전체 ID.
        assert_eq!(resolve(&short, &Aliases::new(), [id(1), id(2)]), Ok(id(1)));
        // 같은 기기가 두 곳(허용 목록 · 나가는 연결)에 있어도 하나다.
        assert_eq!(resolve(&short, &Aliases::new(), [id(1), id(1)]), Ok(id(1)));
        // 별칭 파일에만 있는 기기도 아는 기기다.
        let mut aliases = Aliases::new();
        assert_eq!(aliases.set("office", id(1)), Ok(None));
        assert_eq!(resolve(&short, &aliases, []), Ok(id(1)));
        // 둘에 맞으면 고르지 않는다 — 더 길게 치면 풀린다.
        let twin = twin_of_one();
        assert_eq!(twin.to_string()[..10], one[..10]);
        assert_eq!(
            resolve(&short, &Aliases::new(), [id(1), twin]),
            Err(ResolveError::Ambiguous(one[..10].to_owned(), 2))
        );
        let longer = PeerRef::Word(one[..56].to_owned());
        assert_eq!(resolve(&longer, &Aliases::new(), [id(1), twin]), Ok(id(1)));
        // 너무 짧은 앞부분은 하나에만 맞아도 받지 않는다.
        assert_eq!(
            resolve(
                &PeerRef::Word(one[..5].to_owned()),
                &Aliases::new(),
                [id(1)]
            ),
            Err(ResolveError::TooShort(one[..5].to_owned()))
        );
        assert_eq!(
            resolve(
                &PeerRef::Word(one[..6].to_owned()),
                &Aliases::new(),
                [id(1)]
            ),
            Ok(id(1))
        );
    }

    #[test]
    fn the_file_round_trips_and_one_bad_line_rejects_all_of_it() {
        let mut aliases = Aliases::new();
        assert_eq!(aliases.set("office", id(1)), Ok(None));
        assert_eq!(aliases.set("home-pc", id(2)), Ok(None));
        let text = aliases.to_text();
        assert_eq!(
            text,
            format!("alias home-pc {}\nalias office {}\n", id(2), id(1))
        );
        assert_eq!(Aliases::parse(&text), Ok(aliases.clone()));
        let noted = format!("# names\n\n{text}  # the end\n");
        assert_eq!(Aliases::parse(&noted), Ok(aliases.clone()));
        assert_eq!(aliases.name_of(&id(1)), Some("office"));
        assert_eq!(aliases.name_of(&id(3)), None);
        assert_eq!(
            aliases.shown(&id(1)),
            format!("office ({}…)", id(1).short())
        );
        assert_eq!(aliases.shown(&id(3)), id(3).to_string());
        for (bad, line) in [
            (format!("{text}alias office {}\n", id(3)), 3),
            (format!("alias Office {}\n", id(1)), 1),
            (format!("alias nlab {}\n", id(1)), 1),
            ("alias office nlabc\n".to_owned(), 1),
            (format!("alias office {} extra\n", id(1)), 1),
            (format!("{text}name office\n"), 3),
        ] {
            assert_eq!(Aliases::parse(&bad).map_err(|e| e.line), Err(line), "{bad}");
        }
    }
}
