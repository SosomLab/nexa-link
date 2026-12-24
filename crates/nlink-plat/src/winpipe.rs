//! Windows 제어 통로의 파이프 만들기 — 접근 권한을 정해 이름 있는 파이프를 연다.
//!
//! 이름 있는 파이프를 기본 권한으로 만들면 **모든 사용자가 읽기로 붙을 수 있다**. 제어 통로는 허용 목록을
//! 고치는 요청까지 받으므로(docs/01 §6) 만든 계정 · 시스템 · 관리자만 붙게 해야 하는데, 권한을 주는 길이
//! Windows의 C 함수(보안 설명자)뿐이다. 그래서 **이 파일 하나에만** `unsafe`를 허용한다(작업 공간 기본은
//! 금지 · docs/10 §1 DR-20). 하는 일은 둘뿐이다: 권한 글(SDDL)을 보안 설명자로 바꾸기 · 그것을 달아
//! 파이프 만들기. 파이프를 읽고 쓰는 일은 여기에 없다(`platform.rs`의 안전한 코드).
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::io;

use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};

#[link(name = "advapi32")]
extern "system" {
    // <sddl.h> — 권한 글을 보안 설명자로 바꾼다. 결과는 LocalAlloc으로 잡은 메모리다.
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        revision: u32,
        descriptor: *mut *mut c_void,
        size: *mut u32,
    ) -> i32;
}

/// `SECURITY_ATTRIBUTES`(<minwinbase.h>)와 같은 모양.
#[repr(C)]
struct SecurityAttributes {
    length: u32,
    descriptor: *mut c_void,
    inherit: i32,
}

/// 붙을 수 있는 쪽 = 시스템(SY) · 관리자(BA) · 이 파이프의 주인(OW = 만든 계정). 그 밖은 아무도 없다
/// (`P` = 위에서 물려받지 않는다).
const OWNER_ONLY: &str = "D:P(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;OW)";
/// 권한 글의 판(`SDDL_REVISION_1`).
const SDDL_REVISION: u32 = 1;

/// 파이프에 달 접근 권한. 에이전트 하나가 하나를 만들어 끝날 때까지 쓴다 — 풀지 않는다(프로세스가 끝나면
/// OS가 거둔다 · 통로의 새 연결마다 다시 쓰므로 먼저 풀 수 없다).
#[derive(Debug)]
pub(crate) struct PipeSecurity {
    /// 보안 설명자의 주소(스레드 사이로 넘길 수 있게 수로 둔다 — 읽기만 한다).
    descriptor: usize,
}

impl PipeSecurity {
    /// 만든 계정 · 시스템 · 관리자만 붙을 수 있는 권한.
    pub(crate) fn owner_only() -> io::Result<Self> {
        let sddl: Vec<u16> = OWNER_ONLY.encode_utf16().chain([0]).collect();
        let mut descriptor: *mut c_void = std::ptr::null_mut();
        // SAFETY: `sddl`은 0으로 끝나는 UTF-16 글이고 호출 동안 살아 있다. `descriptor`는 결과 주소를 받을
        // 이 함수의 지역 변수다. 크기는 필요 없어 NULL을 준다(문서가 허용한다).
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl.as_ptr(),
                SDDL_REVISION,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 || descriptor.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self {
            descriptor: descriptor as usize,
        })
    }

    /// 이 권한을 단 파이프 하나(연결 하나를 받는 자리)를 만든다. `first`면 그 이름의 첫 파이프여야 한다 —
    /// 남이 같은 이름을 먼저 만들어 두었으면 실패한다(가로채기 방지). 다른 PC에서는 붙지 못한다.
    pub(crate) fn create(
        &self,
        name: &str,
        first: bool,
        max: usize,
    ) -> io::Result<NamedPipeServer> {
        let mut attrs = SecurityAttributes {
            length: u32::try_from(std::mem::size_of::<SecurityAttributes>())
                .map_err(|_| io::ErrorKind::InvalidInput)?,
            descriptor: self.descriptor as *mut c_void,
            inherit: 0,
        };
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .max_instances(max);
        // SAFETY: `attrs`는 SECURITY_ATTRIBUTES와 같은 모양(`repr(C)`)이고 호출 동안 살아 있다. 그 안의
        // 보안 설명자는 `owner_only`가 만든 것으로 프로세스가 끝날 때까지 풀리지 않는다. 호출은 값을 읽기만 한다.
        unsafe {
            options.create_with_security_attributes_raw(name, std::ptr::addr_of_mut!(attrs).cast())
        }
    }
}
