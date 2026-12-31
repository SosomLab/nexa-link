//! 빌드 스크립트 — Windows 실행 파일 `nexa-link-ui.exe`에 아이콘과 버전 정보를 넣는다(T-92 ⑧).
//! 본체 = `packaging/windows/winres.rs`(두 실행 파일이 함께 쓴다 · 외부 crate 없음 · 다른 OS에서는 아무 일도 하지 않는다).
include!("../../packaging/windows/winres.rs");

fn main() {
    embed_windows_resources("nexa-link-ui.rc", "nexa-link-ui");
}
