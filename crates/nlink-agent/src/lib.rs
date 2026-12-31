//! Nexa Link 에이전트 런타임(wrapper 층).
//!
//! core의 전송 포트([`nlink_core::transport`]) 위에서 로컬 연결과 터널 스트림을 잇는다.
//! 어느 전송 기술인지는 모른다 — 포트의 구현을 받아 쓴다.

pub mod activity;
pub mod mem;
pub mod redial;
pub mod relay;
pub mod sessions;
pub mod settings;
pub mod tunnel;
pub mod udp;
