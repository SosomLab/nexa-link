// 반납 호출 탐침(진단용 · 제품에 들어가지 않는다) — macOS의 malloc_zone_pressure_relief가 이 기기에서
// 빈 메모리를 실제로 돌려주는가(TODO T-54 · DR-17 · docs/journal/2026-12-24.md §82).
//
//   clang -O1 -Wall -o <자리>/reclaim_probe scripts/lib/reclaim_probe.c && <자리>/reclaim_probe
//
// 1~32 KB를 섞어 약 10 MB를 잡아 쓰고, 10%만 남기거나(keep10) 모두(freeall) 해제한 뒤 반납을 시킨다.
// 경우마다 새 자식 프로세스에서 돈다 — 앞 경우의 힙이 섞이지 않게. 끝 글자는 반납을 부른 차례다:
//   _null = NULL(모든 영역 · 제품이 쓰는 방식) 먼저, 그다음 기본 영역 / _zone = 그 반대
//   _none = 부르지 않고 같은 시간만 기다린다(견줄 기준)
// 판정은 before_kb → after_*_kb로 한다. relief_*_bytes로는 하지 않는다: 메모리가 실제로 줄어도 늘 0이다
// (Intel Mac 실측 240회 · 공개된 libmalloc의 szone_pressure_relief도 돌려줄 값을 세지 않는다).
// 같은 기기에서도 실행마다 다르다(할당기가 해제 때 스스로 돌려주기도 한다) — 여러 번 돌려 분포로 본다.
// 출력은 한 줄에 `키=값`. 종료 코드는 늘 0(수치를 보는 도구지 판정하는 도구가 아니다).
#include <stdio.h>

#ifndef __APPLE__
int main(void) {
    puts("unsupported=1");
    return 0;
}
#else
#include <mach/mach.h>
#include <malloc/malloc.h>
#include <stdlib.h>
#include <string.h>
#include <sys/sysctl.h>
#include <sys/wait.h>
#include <unistd.h>

enum { COUNT = 640 };
static void *blocks[COUNT];

// `vmmap`의 physical footprint와 같은 값(measure.sh의 mem_kb). 읽지 못하면 -1.
static long footprint_kb(void) {
    task_vm_info_data_t info;
    mach_msg_type_number_t n = TASK_VM_INFO_COUNT;
    if (task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &n) != KERN_SUCCESS) return -1;
    return (long)(info.phys_footprint / 1024);
}

static void run(const char *name, int keep_every, const char *order) {
    unsigned seed = 1;
    size_t total = 0;
    long idle = footprint_kb();
    for (int i = 0; i < COUNT; i++) {
        seed = seed * 1103515245u + 12345u; // 늘 같은 순서 — 기기끼리 견줄 수 있게
        size_t size = 1024 + (seed >> 16) % (31 * 1024 + 1);
        blocks[i] = malloc(size);
        if (!blocks[i]) return;
        memset(blocks[i], 0xA5, size); // 쪽을 실제로 더럽힌다
        total += size;
    }
    long loaded = footprint_kb();
    for (int i = 0; i < COUNT; i++) {
        if (keep_every && i % keep_every == 0) continue;
        free(blocks[i]);
    }
    malloc_statistics_t st;
    malloc_zone_statistics(NULL, &st);
    printf("%s_%s_allocated_kb=%zu\n", name, order, total / 1024);
    printf("%s_%s_idle_kb=%ld\n", name, order, idle);
    printf("%s_%s_loaded_kb=%ld\n", name, order, loaded);
    printf("%s_%s_in_use_kb=%zu\n", name, order, st.size_in_use / 1024);
    printf("%s_%s_before_kb=%ld\n", name, order, footprint_kb());
    int none = strcmp(order, "none") == 0, zone_first = strcmp(order, "zone") == 0;
    for (int step = 0; step < 2 && !none; step++) {
        int zone = (step == 0) == zone_first;
        size_t got = malloc_zone_pressure_relief(zone ? malloc_default_zone() : NULL, 0);
        const char *what = zone ? "zone" : "null";
        printf("%s_%s_relief_%s_bytes=%zu\n", name, order, what, got);
        printf("%s_%s_after_%s_kb=%ld\n", name, order, what, footprint_kb());
    }
    sleep(1); // 늦게 반영되는 것이 있는지
    printf("%s_%s_after_1s_kb=%ld\n", name, order, footprint_kb());
}

int main(void) {
    static const char *const orders[] = {"null", "zone", "none"};
    char os[64] = "?";
    size_t len = sizeof os;
    int translated = 0;
    sysctlbyname("kern.osproductversion", os, &len, NULL, 0);
    len = sizeof translated;
    sysctlbyname("sysctl.proc_translated", &translated, &len, NULL, 0);
#ifdef __arm64__
    puts("arch=arm64");
#else
    puts("arch=x86_64");
#endif
    printf("os=%s\nrosetta=%d\npage_bytes=%d\nkernel_page_bytes=%lu\n", os, translated, getpagesize(),
           (unsigned long)vm_kernel_page_size);
    for (int i = 0; i < 6; i++) {
        fflush(stdout);
        pid_t pid = fork();
        if (pid == 0) {
            if (i < 3) run("keep10", 10, orders[i]);
            else run("freeall", 0, orders[i - 3]);
            fflush(stdout);
            _exit(0);
        }
        if (pid < 0) puts("fork_failed=1");
        else waitpid(pid, NULL, 0);
    }
    return 0;
}
#endif
