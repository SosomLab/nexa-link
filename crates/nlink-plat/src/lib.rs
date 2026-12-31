//! Nexa Link — OS 결합 층(wrapper · DR-8).
//!
//! 홈 폴더 · 파일 권한 · 제어 통로 · 끝내기 신호 · 로그인 자동 시작처럼 **OS마다 달라지는 것**을
//! 한 크레이트에 모은다. 전송 어댑터(`nlink-iroh`)에 기대지 않으므로 외부 C 빌드가 없고,
//! 그래서 게이트가 Windows · Linux 대상으로 교차 정적 분석할 수 있다 — OS 분기의 미사용 코드 ·
//! 컴파일 오류를 CI까지 가지 않고 잡는 것이 이 크레이트를 뗀 까닭이다(journal 2026-12-24 §38).

pub mod autostart;
pub mod clipboard;
pub mod home;
pub mod login;
pub mod memory;
pub mod open;
pub mod platform;
pub mod service;
pub mod theme;
#[cfg(windows)]
mod winpipe;
