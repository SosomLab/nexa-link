//! 쓰지 않는 메모리를 OS에 돌려준다(DR-17 — 동작 중에 늘어도 유휴에는 최소).
//!
//! 시스템 할당기는 해제된 메모리를 다시 쓰려고 붙들어 둔다. 부하가 지나간 뒤 그 양이 상주 메모리의
//! 대부분이 된다(macOS 실측: 쓰는 힙 0.5 MB · 붙든 것 9.3 MB). 할당기에 반납을 시키는 호출은 OS마다
//! 다르고 C 함수라, **이 파일 하나에만** `unsafe`를 허용한다(작업 공간 기본은 금지 · docs/10 §1 DR-17).
//! 부르는 함수는 모두 인자가 고정이다. 포인터를 넘기는 것은 Windows의 한 호출뿐이고(값 둘짜리 고정 구조체를
//! 읽기만 하라고 빌려준다) 받아 오는 포인터는 없다.
#![allow(unsafe_code)]

/// 반납을 시도한 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Released {
    /// 할당기에 반납을 시켰다.
    Done,
    /// 이 OS · C 라이브러리에서는 방법이 없다(조용히 넘기지 않고 호출자가 알 수 있게).
    Unsupported,
}

/// 할당기가 붙들고 있는 빈 메모리를 OS에 돌려준다. 쓰고 있는 메모리는 건드리지 않는다.
pub fn release_unused() -> Released {
    imp::release()
}

#[cfg(target_os = "macos")]
mod imp {
    use super::Released;
    use std::ffi::c_void;

    extern "C" {
        // <malloc/malloc.h> — zone = NULL이면 모든 영역, goal = 0이면 가능한 만큼.
        fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
    }

    pub(super) fn release() -> Released {
        // SAFETY: NULL 영역과 0은 문서에 적힌 쓰임(전체 · 최대)이며 메모리를 넘기거나 받지 않는다.
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
        Released::Done
    }
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
mod imp {
    use super::Released;
    use std::ffi::c_int;

    extern "C" {
        // <malloc.h>(glibc) — 힙 꼭대기와 빈 쪽을 돌려준다. pad = 0이면 남기지 않는다.
        fn malloc_trim(pad: usize) -> c_int;
    }

    pub(super) fn release() -> Released {
        // SAFETY: 인자는 값 하나이고 메모리를 넘기거나 받지 않는다. glibc는 이 호출을 스레드 안전하게 한다.
        unsafe { malloc_trim(0) };
        Released::Done
    }
}

#[cfg(windows)]
mod imp {
    use super::Released;
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn GetProcessHeap() -> *mut c_void;
        fn HeapCompact(heap: *mut c_void, flags: u32) -> usize;
        fn GetCurrentProcess() -> *mut c_void;
        fn SetProcessWorkingSetSize(process: *mut c_void, min: usize, max: usize) -> i32;
        fn HeapSetInformation(
            heap: *mut c_void,
            class: u32,
            info: *const c_void,
            len: usize,
        ) -> i32;
    }

    /// `HEAP_OPTIMIZE_RESOURCES_INFORMATION`(<winnt.h>) — 판 번호 1 · 깃발 0.
    #[repr(C)]
    struct OptimizeResources {
        version: u32,
        flags: u32,
    }
    /// `HeapOptimizeResources`(HEAP_INFORMATION_CLASS의 3) — 힙의 캐시를 정리하고 가능하면 빈 메모리의 확정을 푼다.
    const HEAP_OPTIMIZE_RESOURCES: u32 = 3;

    pub(super) fn release() -> Released {
        // SAFETY: 두 손잡이는 이 프로세스 자신의 것(닫을 필요 없는 가짜 손잡이)이고, 나머지 인자는 값이다.
        // HeapCompact = 빈 힙 구역을 합친다 · (최소, 최대) = (전부 1)은 작업 집합을 비우라는 문서화된 값이다.
        // HeapSetInformation(NULL, HeapOptimizeResources) = 이 프로세스에서 LFH를 쓰는 모든 힙의 캐시를 정리하고
        // 가능하면 확정을 푼다(Windows 8.1부터의 기능 — Rust의 Windows 대상은 10부터라 그 전 판은 대상 밖이다 ·
        // 결과는 보지 않는다). 넘기는 포인터는 이 함수의
        // 지역 값이고 호출이 끝날 때까지 살아 있으며, 크기는 그 구조체의 것이다. 작업 집합만 비워서는 잡아 둔
        // 메모리(private bytes)가 줄지 않았다(CI 러너 실측 · docs/journal/2026-12-26.md).
        let info = OptimizeResources {
            version: 1,
            flags: 0,
        };
        unsafe {
            HeapCompact(GetProcessHeap(), 0);
            HeapSetInformation(
                std::ptr::null_mut(),
                HEAP_OPTIMIZE_RESOURCES,
                std::ptr::from_ref(&info).cast(),
                std::mem::size_of::<OptimizeResources>(),
            );
            SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
        }
        Released::Done
    }
}

#[cfg(not(any(
    target_os = "macos",
    all(target_os = "linux", target_env = "gnu"),
    windows
)))]
mod imp {
    pub(super) fn release() -> super::Released {
        super::Released::Unsupported
    }
}

#[cfg(test)]
mod tests {
    use super::{release_unused, Released};

    #[test]
    fn releasing_keeps_live_memory_intact() {
        let live: Vec<Vec<u8>> = (0..64_u8).map(|i| vec![i; 4096]).collect();
        drop((0..256).map(|_| vec![0u8; 65_536]).collect::<Vec<_>>());
        let got = release_unused();
        assert!(live
            .iter()
            .enumerate()
            .all(|(i, v)| v.iter().all(|b| usize::from(*b) == i)));
        let supported = cfg!(any(
            target_os = "macos",
            all(target_os = "linux", target_env = "gnu"),
            windows
        ));
        assert_eq!(got == Released::Done, supported);
    }
}
