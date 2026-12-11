use crate::error::{Result, WorkspaceError};

/// Windows build threshold for ConPTY `PSEUDOCONSOLE_PASSTHROUGH_MODE` (Windows 11 22H2+).
pub const WIN11_PASSTHROUGH_MIN_BUILD: u32 = 22621;

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed};
    use std::ptr;

    use windows_sys::Win32::Foundation::{
        CloseHandle, FILETIME, GetLastError, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject, TerminateJobObject,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        PROCESS_SET_QUOTA, PROCESS_TERMINATE,
    };

    use super::*;

    #[repr(C)]
    struct OsVersionInfoExW {
        dw_os_version_info_size: u32,
        dw_major_version: u32,
        dw_minor_version: u32,
        dw_build_number: u32,
        dw_platform_id: u32,
        sz_csd_version: [u16; 128],
        w_service_pack_major: u16,
        w_service_pack_minor: u16,
        w_suite_mask: u16,
        w_product_type: u8,
        w_reserved: u8,
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(lp_version_information: *mut OsVersionInfoExW) -> i32;
    }

    /// Queries the true OS build number directly from `ntdll!RtlGetVersion` (unspoofed by manifests).
    pub fn windows_build_number() -> u32 {
        unsafe {
            let mut info: OsVersionInfoExW = zeroed();
            info.dw_os_version_info_size = size_of::<OsVersionInfoExW>() as u32;
            let status = RtlGetVersion(&mut info);
            if status == 0 {
                info.dw_build_number
            } else {
                0
            }
        }
    }

    pub fn supports_conpty_passthrough() -> bool {
        windows_build_number() >= WIN11_PASSTHROUGH_MIN_BUILD
    }

    /// Dedicated Win32 Job Object configured with `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`.
    /// Dropping or explicitly terminating this handle atomically terminates the assigned
    /// child process and all of its descendant processes.
    pub struct WinJobObject {
        handle: HANDLE,
    }

    // SAFETY: Win32 Job Object handles are kernel handles safe to send across threads.
    unsafe impl Send for WinJobObject {}
    unsafe impl Sync for WinJobObject {}

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    impl WinJobObject {
        pub fn new() -> Result<Self> {
            unsafe {
                let handle = CreateJobObjectW(ptr::null(), ptr::null());
                if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                    return Err(WorkspaceError::Win32 {
                        op: "CreateJobObjectW",
                        code: GetLastError(),
                    });
                }

                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;

                let ok = SetInformationJobObject(
                    handle,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const c_void,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                if ok == 0 {
                    let err = GetLastError();
                    CloseHandle(handle);
                    return Err(WorkspaceError::Win32 {
                        op: "SetInformationJobObject",
                        code: err,
                    });
                }

                Ok(Self { handle })
            }
        }

        /// Assigns a running process by PID to this Job Object and returns its
        /// kernel creation timestamp (`lpCreationTime`, 100ns intervals since 1601-01-01)
        /// for composite incarnation tracking.
        pub fn assign_pid(&self, pid: u32) -> Result<u64> {
            unsafe {
                let raw = OpenProcess(
                    PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                    0,
                    pid,
                );
                if raw.is_null() || raw == INVALID_HANDLE_VALUE {
                    return Err(WorkspaceError::Win32 {
                        op: "OpenProcess",
                        code: GetLastError(),
                    });
                }
                let proc_handle = OwnedHandle(raw);

                // Assign immediately to minimize the spawn-to-job race window, then query creation time.
                let assigned = AssignProcessToJobObject(self.handle, proc_handle.0);
                if assigned == 0 {
                    return Err(WorkspaceError::Win32 {
                        op: "AssignProcessToJobObject",
                        code: GetLastError(),
                    });
                }

                query_process_start_time(proc_handle.0)
            }
        }

        /// Explicitly terminates every process in the job tree with exit code 1.
        pub fn terminate(&self) {
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
            }
        }
    }

    impl Drop for WinJobObject {
        fn drop(&mut self) {
            unsafe {
                let _ = TerminateJobObject(self.handle, 1);
                CloseHandle(self.handle);
            }
        }
    }

    pub fn query_pid_start_time(pid: u32) -> Result<u64> {
        unsafe {
            let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if raw.is_null() || raw == INVALID_HANDLE_VALUE {
                return Err(WorkspaceError::Win32 {
                    op: "OpenProcess(QUERY_LIMITED)",
                    code: GetLastError(),
                });
            }
            let proc_handle = OwnedHandle(raw);
            query_process_start_time(proc_handle.0)
        }
    }

    /// Checks whether a specific `(pid, expected_start_time_100ns)` incarnation is still alive.
    pub fn is_incarnation_alive(pid: u32, expected_start_time_100ns: u64) -> bool {
        unsafe {
            let raw = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if raw.is_null() || raw == INVALID_HANDLE_VALUE {
                return false;
            }
            let proc_handle = OwnedHandle(raw);
            match query_process_start_time(proc_handle.0) {
                Ok(actual_start) if actual_start == expected_start_time_100ns => {
                    let mut exit_code: u32 = 0;
                    GetExitCodeProcess(proc_handle.0, &mut exit_code) != 0
                        && exit_code == STILL_ACTIVE as u32
                }
                _ => false,
            }
        }
    }

    unsafe fn query_process_start_time(proc_handle: HANDLE) -> Result<u64> {
        unsafe {
            let mut creation: FILETIME = zeroed();
            let mut exit: FILETIME = zeroed();
            let mut kernel: FILETIME = zeroed();
            let mut user: FILETIME = zeroed();
            let ok = GetProcessTimes(proc_handle, &mut creation, &mut exit, &mut kernel, &mut user);
            if ok == 0 {
                return Err(WorkspaceError::Win32 {
                    op: "GetProcessTimes",
                    code: GetLastError(),
                });
            }
            Ok(((creation.dwHighDateTime as u64) << 32) | (creation.dwLowDateTime as u64))
        }
    }
}

#[cfg(windows)]
pub use imp::{
    WinJobObject, is_incarnation_alive, query_pid_start_time, supports_conpty_passthrough,
    windows_build_number,
};

#[cfg(not(windows))]
mod stub {
    use super::*;
    pub fn windows_build_number() -> u32 { 0 }
    pub fn supports_conpty_passthrough() -> bool { false }
    pub struct WinJobObject;
    impl WinJobObject {
        pub fn new() -> Result<Self> { Ok(Self) }
        pub fn assign_pid(&self, _pid: u32) -> Result<u64> { Ok(0) }
        pub fn terminate(&self) {}
    }
    pub fn query_pid_start_time(_pid: u32) -> Result<u64> { Ok(0) }
    pub fn is_incarnation_alive(_pid: u32, _expected: u64) -> bool { false }
}

#[cfg(not(windows))]
pub use stub::{
    WinJobObject, is_incarnation_alive, query_pid_start_time, supports_conpty_passthrough,
    windows_build_number,
};
