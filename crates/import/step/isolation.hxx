// Native limits are installed before OCCT sees any input. The parent also
// enforces the deadline, validates the output size and can cancel at any time.
#pragma once

#include <algorithm>
#include <cstdint>
#include <cstdio>

namespace limits {
constexpr std::uint64_t memory = 1536ULL * 1024 * 1024;
constexpr std::uint64_t output = 72ULL * 1024 * 1024;
constexpr unsigned cpu_seconds = 30;
constexpr unsigned wall_seconds = 35;
}

#ifdef _WIN32
#include <fcntl.h>
#include <io.h>
#include <windows.h>

inline std::FILE* geometry_stream() {
    // The Windows CRT defaults to text mode, which can change arbitrary bytes.
    const int out = _dup(_fileno(stdout));
    if (out < 0 || _dup2(_fileno(stderr), _fileno(stdout)) < 0 ||
        _setmode(out, _O_BINARY) < 0 || _setmode(_fileno(stdin), _O_BINARY) < 0) return nullptr;
    return _fdopen(out, "wb");
}

inline bool restrict_converter() {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
    HANDLE job = CreateJobObjectW(nullptr, nullptr);
    if (!job) return false;
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION caps{};
    caps.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY |
        JOB_OBJECT_LIMIT_PROCESS_TIME | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
    caps.BasicLimitInformation.ActiveProcessLimit = 1;
    caps.BasicLimitInformation.PerProcessUserTimeLimit.QuadPart =
        limits::cpu_seconds * 10000000LL; // Job accounting uses 100 ns ticks.
    caps.ProcessMemoryLimit = limits::memory;
    const bool assigned = SetInformationJobObject(job, JobObjectExtendedLimitInformation,
        &caps, sizeof(caps)) && AssignProcessToJobObject(job, GetCurrentProcess());
    // Job limits remain in force for the lifetime of the associated process.
    CloseHandle(job);
    if (!assigned) return false;
    HANDLE timer = nullptr;
    return CreateTimerQueueTimer(&timer, nullptr,
        [](void*, BOOLEAN) { TerminateProcess(GetCurrentProcess(), 8); },
        nullptr, limits::wall_seconds * 1000, 0, WT_EXECUTEONLYONCE) != 0;
}
#else
#include <sys/resource.h>
#include <unistd.h>
#ifdef __APPLE__
#include <mach/mach.h>
#endif

inline std::FILE* geometry_stream() {
    std::FILE* out = fdopen(dup(STDOUT_FILENO), "wb");
    if (!out || dup2(STDERR_FILENO, STDOUT_FILENO) < 0) return nullptr;
    return out;
}

inline bool limit(int resource, rlim_t maximum) {
    rlimit current{};
    if (getrlimit(resource, &current) != 0) return false;
    const auto value = std::min(current.rlim_cur, maximum);
    rlimit cap{value, value};
    return setrlimit(resource, &cap) == 0;
}

inline bool restrict_converter() {
    rlim_t address_space = limits::memory;
#ifdef __APPLE__
    // The macOS shared cache can already map more than 1.5 GiB at startup.
    // Bound additional address space from the pre-import baseline.
    mach_task_basic_info_data_t info{};
    mach_msg_type_number_t count = MACH_TASK_BASIC_INFO_COUNT;
    if (task_info(mach_task_self(), MACH_TASK_BASIC_INFO,
            reinterpret_cast<task_info_t>(&info), &count) != KERN_SUCCESS) return false;
    address_space += info.virtual_size;
#endif
    if (!limit(RLIMIT_CORE, 0) || !limit(RLIMIT_AS, address_space) ||
        !limit(RLIMIT_CPU, limits::cpu_seconds) || !limit(RLIMIT_FSIZE, limits::output)) return false;
    alarm(limits::wall_seconds);
    return true;
}
#endif
