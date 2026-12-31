//! Nexa Link core — 터널의 본체 로직.
//!
//! 이 크레이트는 OS API · 실행 형태(CLI · 서비스) · 화면을 모른다(DR-8).
//! 외부 크레이트에 의존하지 않고 입출력을 하지 않는다 — 시간 · 네트워크는 인자나 포트(trait)로 받는다.
//! 그래서 모든 판정을 소켓 없이 시험한다.

#![forbid(unsafe_code)]

pub mod acl;
pub mod alias;
pub mod class;
pub mod control;
pub mod diag;
pub mod id;
pub mod idle;
pub mod policy;
pub mod redial;
pub mod safety;
pub mod service;
pub mod sha256;
pub mod transport;
pub mod wire;

/// 크레이트 버전(작업공간 버전과 같다).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
