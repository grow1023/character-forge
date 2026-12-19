//! Resident memory of this process in KB, read in-process (no helper command is started).

#[cfg(target_os = "macos")]
mod mach {
    #[repr(C)]
    #[derive(Default)]
    pub struct TimeValue {
        pub seconds: i32,
        pub microseconds: i32,
    }

    /// struct mach_task_basic_info from <mach/task_info.h>.
    #[repr(C)]
    #[derive(Default)]
    pub struct MachTaskBasicInfo {
        pub virtual_size: u64,
        pub resident_size: u64,
        pub resident_size_max: u64,
        pub user_time: TimeValue,
        pub system_time: TimeValue,
        pub policy: i32,
        pub suspend_count: i32,
    }

    pub const MACH_TASK_BASIC_INFO: u32 = 20;

    unsafe extern "C" {
        pub static mach_task_self_: u32;
        pub fn task_info(
            task: u32,
            flavor: u32,
            info: *mut MachTaskBasicInfo,
            count: *mut u32,
        ) -> i32;
    }
}

#[cfg(target_os = "macos")]
pub fn rss_kb() -> u64 {
    let mut info = mach::MachTaskBasicInfo::default();
    let mut count = (std::mem::size_of::<mach::MachTaskBasicInfo>() / 4) as u32;
    // SAFETY: task_info writes at most count 32-bit words into info, which is a repr(C)
    // struct of exactly that size; mach_task_self_ is the port of this task, set by libSystem.
    let rc = unsafe {
        mach::task_info(
            mach::mach_task_self_,
            mach::MACH_TASK_BASIC_INFO,
            &mut info,
            &mut count,
        )
    };
    if rc == 0 {
        info.resident_size / 1024
    } else {
        0
    }
}

#[cfg(target_os = "linux")]
pub fn rss_kb() -> u64 {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1).and_then(|v| v.parse().ok()))
        })
        .unwrap_or(0)
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn rss_kb() -> u64 {
    0
}
