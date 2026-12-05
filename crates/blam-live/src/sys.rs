//! The platform side: finding the game process and reaching its memory.
//!
//! Declared against the Win32 API directly rather than through a binding crate,
//! because the surface used here is a handful of functions and structs, and the
//! workspace has no other reason to carry a Windows crate.

use crate::{Error, Result};

/// A loaded module: where it is in the process and which file it came from.
#[derive(Debug, Clone)]
pub struct ModuleInfo {
    pub base: u64,
    pub size: u64,
    pub path: std::path::PathBuf,
}

/// A running process we might attach to.
#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub exe: String,
}

/// A thread of the target and where its thread environment block is.
#[derive(Debug, Clone, Copy)]
pub struct ThreadInfo {
    pub tid: u32,
    pub teb: u64,
}

/// One committed, readable span of the target's address space.
#[derive(Debug, Clone, Copy)]
pub struct Region {
    pub base: u64,
    pub size: u64,
    pub protect: u32,
}

#[cfg(windows)]
mod imp {
    use super::{Error, ModuleInfo, ProcessInfo, Region, Result};
    use std::io;

    type Handle = isize;

    const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
    const PROCESS_VM_READ: u32 = 0x0010;
    const PROCESS_VM_WRITE: u32 = 0x0020;
    const PROCESS_VM_OPERATION: u32 = 0x0008;

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    /// Snapshot every thread in the system; entries carry their owner's pid.
    const TH32CS_SNAPTHREAD: u32 = 0x0000_0004;
    const THREAD_QUERY_LIMITED_INFORMATION: u32 = 0x0800;
    /// `THREADINFOCLASS::ThreadBasicInformation`.
    const THREAD_BASIC_INFORMATION: u32 = 0;
    /// Snapshot the target's loaded modules, 64-bit included. Needed to find
    /// where the game image is mapped so a statically resolved RVA becomes a
    /// runtime address.
    const TH32CS_SNAPMODULE: u32 = 0x0000_0008;
    const TH32CS_SNAPMODULE32: u32 = 0x0000_0010;
    const MEM_COMMIT: u32 = 0x1000;
    /// Heap allocations are private. Image and mapped-file regions cannot hold a
    /// tag heap, and skipping them is a statement about what a heap *is* rather
    /// than a guess about size — which is the distinction that matters, because
    /// a size filter here silently skips the very regions the tag lives in.
    const MEM_PRIVATE: u32 = 0x0002_0000;

    const PAGE_READWRITE: u32 = 0x04;
    const PAGE_EXECUTE_READWRITE: u32 = 0x40;
    const PAGE_WRITECOPY: u32 = 0x08;
    const PAGE_EXECUTE_WRITECOPY: u32 = 0x80;
    /// Pages that can hold a tag heap: private, writable data.
    const WRITABLE: [u32; 4] = [
        PAGE_READWRITE,
        PAGE_EXECUTE_READWRITE,
        PAGE_WRITECOPY,
        PAGE_EXECUTE_WRITECOPY,
    ];
    /// Guard and no-access pages must never be touched; reading one is a fault
    /// in the target, not in us, and would be a rude way to crash the game.
    const PAGE_GUARD: u32 = 0x100;
    const PAGE_NOACCESS: u32 = 0x01;

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct MemoryBasicInformation {
        base_address: usize,
        allocation_base: usize,
        allocation_protect: u32,
        partition_id: u16,
        _pad: u16,
        region_size: usize,
        state: u32,
        protect: u32,
        kind: u32,
        _alignment: u32,
    }

    #[repr(C)]
    struct ProcessEntry32W {
        size: u32,
        usage: u32,
        process_id: u32,
        default_heap_id: usize,
        module_id: u32,
        threads: u32,
        parent_process_id: u32,
        pri_class_base: i32,
        flags: u32,
        exe_file: [u16; 260],
    }

    #[repr(C)]
    struct ModuleEntry32W {
        size: u32,
        module_id: u32,
        process_id: u32,
        glblcnt_usage: u32,
        proccnt_usage: u32,
        mod_base_addr: usize,
        mod_base_size: u32,
        h_module: usize,
        module_name: [u16; 256],
        exe_path: [u16; 260],
    }

    #[repr(C)]
    struct ThreadEntry32 {
        size: u32,
        usage: u32,
        thread_id: u32,
        owner_process_id: u32,
        base_pri: i32,
        delta_pri: i32,
        flags: u32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct ThreadBasicInformation {
        exit_status: i32,
        teb_base_address: usize,
        unique_process: usize,
        unique_thread: usize,
        affinity_mask: usize,
        priority: i32,
        base_priority: i32,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtQueryInformationThread(
            thread: Handle,
            class: u32,
            info: *mut ThreadBasicInformation,
            len: u32,
            returned: *mut u32,
        ) -> i32;
        fn NtSuspendProcess(process: Handle) -> i32;
        fn NtResumeProcess(process: Handle) -> i32;
    }

    extern "system" {
        fn OpenThread(access: u32, inherit: i32, tid: u32) -> Handle;
        fn Thread32First(snap: Handle, entry: *mut ThreadEntry32) -> i32;
        fn Thread32Next(snap: Handle, entry: *mut ThreadEntry32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn CloseHandle(h: Handle) -> i32;
        fn Module32FirstW(snap: Handle, entry: *mut ModuleEntry32W) -> i32;
        fn Module32NextW(snap: Handle, entry: *mut ModuleEntry32W) -> i32;
        fn ReadProcessMemory(
            h: Handle,
            addr: usize,
            buf: *mut u8,
            len: usize,
            read: *mut usize,
        ) -> i32;
        fn WriteProcessMemory(
            h: Handle,
            addr: usize,
            buf: *const u8,
            len: usize,
            written: *mut usize,
        ) -> i32;
        fn VirtualQueryEx(
            h: Handle,
            addr: usize,
            info: *mut MemoryBasicInformation,
            len: usize,
        ) -> usize;
        fn VirtualProtectEx(h: Handle, addr: usize, len: usize, new: u32, old: *mut u32) -> i32;
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snap: Handle, entry: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snap: Handle, entry: *mut ProcessEntry32W) -> i32;
    }

    /// An open handle to the game.
    pub struct Process {
        handle: Handle,
        pub pid: u32,
    }

    impl Drop for Process {
        fn drop(&mut self) {
            unsafe { CloseHandle(self.handle) };
        }
    }

    pub fn running(exe: &str) -> Result<Vec<ProcessInfo>> {
        let mut found = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == -1 {
                return Err(Error::NotRunning(exe.to_string()));
            }
            let mut entry: ProcessEntry32W = std::mem::zeroed();
            entry.size = std::mem::size_of::<ProcessEntry32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut entry);
            while ok != 0 {
                let end = entry
                    .exe_file
                    .iter()
                    .position(|c| *c == 0)
                    .unwrap_or(entry.exe_file.len());
                let name = String::from_utf16_lossy(&entry.exe_file[..end]);
                if name.eq_ignore_ascii_case(exe) {
                    found.push(ProcessInfo {
                        pid: entry.process_id,
                        exe: name,
                    });
                }
                ok = Process32NextW(snap, &mut entry);
            }
            CloseHandle(snap);
        }
        Ok(found)
    }

    impl Process {
        pub fn open(pid: u32) -> Result<Process> {
            let handle = unsafe {
                OpenProcess(
                    PROCESS_QUERY_INFORMATION
                        | PROCESS_VM_READ
                        | PROCESS_VM_WRITE
                        | PROCESS_VM_OPERATION,
                    0,
                    pid,
                )
            };
            if handle == 0 {
                return Err(Error::Open {
                    pid,
                    source: io::Error::last_os_error(),
                });
            }
            Ok(Process { handle, pid })
        }

        /// Run `f` with every thread of the target suspended, so a group of
        /// writes lands between two of its frames rather than across one.
        /// The target resumes even if `f` fails.
        pub fn suspended<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
            const PROCESS_SUSPEND_RESUME: u32 = 0x0800;
            let h = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME, 0, self.pid) };
            if h == 0 {
                return Err(Error::Open { pid: self.pid, source: io::Error::last_os_error() });
            }
            let status = unsafe { NtSuspendProcess(h) };
            if status < 0 {
                unsafe { CloseHandle(h) };
                return Err(Error::Open { pid: self.pid, source: io::Error::other(format!("NtSuspendProcess failed: {status:#x}")) });
            }
            let out = f();
            unsafe {
                NtResumeProcess(h);
                CloseHandle(h);
            }
            out
        }

        pub fn read(&self, addr: u64, len: usize) -> Result<Vec<u8>> {
            let mut buf = vec![0u8; len];
            let got = self.read_into(addr, &mut buf)?;
            buf.truncate(got);
            Ok(buf)
        }

        /// Base address and size of a loaded module by name, case-insensitive
        /// (e.g. the game exe). ASLR relocates the image every launch, so a
        /// statically resolved RVA is only an address once added to this base.
        pub fn module(&self, name: &str) -> Result<(u64, u64)> {
            unsafe {
                let snap =
                    CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid);
                if snap == -1 {
                    return Err(Error::NotRunning(name.to_string()));
                }
                let mut entry: ModuleEntry32W = std::mem::zeroed();
                entry.size = std::mem::size_of::<ModuleEntry32W>() as u32;
                let mut ok = Module32FirstW(snap, &mut entry);
                let mut found = None;
                while ok != 0 {
                    let end = entry
                        .module_name
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(entry.module_name.len());
                    let modname = String::from_utf16_lossy(&entry.module_name[..end]);
                    if modname.eq_ignore_ascii_case(name) {
                        found = Some((entry.mod_base_addr as u64, entry.mod_base_size as u64));
                        break;
                    }
                    ok = Module32NextW(snap, &mut entry);
                }
                CloseHandle(snap);
                found.ok_or_else(|| Error::NotRunning(name.to_string()))
            }
        }

        /// Base, size and on-disk path of a loaded module by name,
        /// case-insensitive. The path is what a build is identified by: the
        /// file's hash selects the profile whose RVAs apply to this image.
        pub fn module_info(&self, name: &str) -> Result<ModuleInfo> {
            unsafe {
                let snap =
                    CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, self.pid);
                if snap == -1 {
                    return Err(Error::NotRunning(name.to_string()));
                }
                let mut entry: ModuleEntry32W = std::mem::zeroed();
                entry.size = std::mem::size_of::<ModuleEntry32W>() as u32;
                let mut ok = Module32FirstW(snap, &mut entry);
                let mut found = None;
                while ok != 0 {
                    let end = entry
                        .module_name
                        .iter()
                        .position(|c| *c == 0)
                        .unwrap_or(entry.module_name.len());
                    let modname = String::from_utf16_lossy(&entry.module_name[..end]);
                    if modname.eq_ignore_ascii_case(name) {
                        let pend = entry
                            .exe_path
                            .iter()
                            .position(|c| *c == 0)
                            .unwrap_or(entry.exe_path.len());
                        found = Some(ModuleInfo {
                            base: entry.mod_base_addr as u64,
                            size: entry.mod_base_size as u64,
                            path: std::path::PathBuf::from(String::from_utf16_lossy(
                                &entry.exe_path[..pend],
                            )),
                        });
                        break;
                    }
                    ok = Module32NextW(snap, &mut entry);
                }
                CloseHandle(snap);
                found.ok_or_else(|| Error::NotRunning(name.to_string()))
            }
        }

        /// Every thread of the process with the address of its thread
        /// environment block. A thread that exits between the snapshot and the
        /// query is skipped, not an error: the list is a photograph either way.
        pub fn threads(&self) -> Result<Vec<super::ThreadInfo>> {
            let mut out = Vec::new();
            unsafe {
                let snap = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
                if snap == -1 {
                    return Err(Error::NotRunning(format!("threads of pid {}", self.pid)));
                }
                let mut entry: ThreadEntry32 = std::mem::zeroed();
                entry.size = std::mem::size_of::<ThreadEntry32>() as u32;
                let mut ok = Thread32First(snap, &mut entry);
                while ok != 0 {
                    if entry.owner_process_id == self.pid {
                        let thread =
                            OpenThread(THREAD_QUERY_LIMITED_INFORMATION, 0, entry.thread_id);
                        if thread != 0 {
                            let mut info = ThreadBasicInformation::default();
                            let status = NtQueryInformationThread(
                                thread,
                                THREAD_BASIC_INFORMATION,
                                &mut info,
                                std::mem::size_of::<ThreadBasicInformation>() as u32,
                                std::ptr::null_mut(),
                            );
                            CloseHandle(thread);
                            if status >= 0 && info.teb_base_address != 0 {
                                out.push(super::ThreadInfo {
                                    tid: entry.thread_id,
                                    teb: info.teb_base_address as u64,
                                });
                            }
                        }
                    }
                    ok = Thread32Next(snap, &mut entry);
                }
                CloseHandle(snap);
            }
            Ok(out)
        }

        /// Read into a caller-owned buffer, returning how many bytes arrived.
        ///
        /// The scan reads gigabytes in 128 MB windows; allocating and zeroing a
        /// fresh buffer for each one is pure waste, so the hot path reuses one.
        pub fn read_into(&self, addr: u64, buf: &mut [u8]) -> Result<usize> {
            let mut got = 0usize;
            let ok = unsafe {
                ReadProcessMemory(
                    self.handle,
                    addr as usize,
                    buf.as_mut_ptr(),
                    buf.len(),
                    &mut got,
                )
            };
            if ok == 0 && got == 0 {
                return Err(Error::Read {
                    addr,
                    len: buf.len(),
                    source: io::Error::last_os_error(),
                });
            }
            Ok(got)
        }

        /// Patch code: like [`Process::write`], but the page stays executable
        /// throughout. `write` drops a page to read/write for the duration,
        /// which would fault any thread running on a code page meanwhile.
        pub fn write_code(&self, addr: u64, data: &[u8]) -> Result<()> {
            const PAGE_EXECUTE_READWRITE: u32 = 0x40;
            let mut old = 0u32;
            let lifted = unsafe {
                VirtualProtectEx(
                    self.handle,
                    addr as usize,
                    data.len(),
                    PAGE_EXECUTE_READWRITE,
                    &mut old,
                )
            };
            let mut put = 0usize;
            let ok = unsafe {
                WriteProcessMemory(
                    self.handle,
                    addr as usize,
                    data.as_ptr(),
                    data.len(),
                    &mut put,
                )
            };
            let err = io::Error::last_os_error();
            if lifted != 0 {
                let mut back = 0u32;
                unsafe { VirtualProtectEx(self.handle, addr as usize, data.len(), old, &mut back) };
            }
            if ok == 0 || put != data.len() {
                return Err(Error::Write {
                    addr,
                    len: data.len(),
                    source: err,
                });
            }
            Ok(())
        }

        /// Write bytes, lifting page protection for the duration if needed.
        ///
        /// The tag heap is already writable, so the protection dance is usually
        /// a no-op — it is here so a caller poking a read-only page gets a clear
        /// success or failure rather than a silent partial write.
        pub fn write(&self, addr: u64, data: &[u8]) -> Result<()> {
            let mut old = 0u32;
            unsafe {
                VirtualProtectEx(
                    self.handle,
                    addr as usize,
                    data.len(),
                    PAGE_READWRITE,
                    &mut old,
                )
            };
            let mut put = 0usize;
            let ok = unsafe {
                WriteProcessMemory(
                    self.handle,
                    addr as usize,
                    data.as_ptr(),
                    data.len(),
                    &mut put,
                )
            };
            let err = io::Error::last_os_error();
            if old != 0 {
                let mut back = 0u32;
                unsafe { VirtualProtectEx(self.handle, addr as usize, data.len(), old, &mut back) };
            }
            if ok == 0 || put != data.len() {
                return Err(Error::Write {
                    addr,
                    len: data.len(),
                    source: err,
                });
            }
            Ok(())
        }

        /// Every committed writable region, in address order.
        ///
        /// Deliberately unbounded in region size: the tag heap lives in regions
        /// of several hundred megabytes up to a couple of gigabytes, so any
        /// "skip the huge ones" filter skips precisely the memory being looked
        /// for and turns a hit into a confident miss.
        pub fn writable_regions(&self) -> Result<Vec<Region>> {
            let mut out = Vec::new();
            let mut addr: usize = 0;
            loop {
                let mut info = MemoryBasicInformation::default();
                let got = unsafe {
                    VirtualQueryEx(
                        self.handle,
                        addr,
                        &mut info,
                        std::mem::size_of::<MemoryBasicInformation>(),
                    )
                };
                if got == 0 {
                    break;
                }
                let size = info.region_size;
                let base = if info.base_address == 0 {
                    addr
                } else {
                    info.base_address
                };
                let prot = info.protect;
                let usable = info.state == MEM_COMMIT
                    && info.kind == MEM_PRIVATE
                    && prot & PAGE_GUARD == 0
                    && prot & PAGE_NOACCESS == 0
                    && WRITABLE.contains(&(prot & 0xFF));
                if usable {
                    out.push(Region {
                        base: base as u64,
                        size: size as u64,
                        protect: prot,
                    });
                }
                let Some(next) = base.checked_add(size.max(0x1000)) else {
                    break;
                };
                addr = next;
            }
            Ok(out)
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::{Error, ModuleInfo, ProcessInfo, Region, Result};

    pub struct Process {
        pub pid: u32,
    }

    pub fn running(_exe: &str) -> Result<Vec<ProcessInfo>> {
        Err(Error::Unsupported)
    }

    impl Process {
        pub fn open(_pid: u32) -> Result<Process> {
            Err(Error::Unsupported)
        }
        pub fn suspended<T>(&self, _f: impl FnOnce() -> Result<T>) -> Result<T> {
            Err(Error::Unsupported)
        }
        pub fn read(&self, _addr: u64, _len: usize) -> Result<Vec<u8>> {
            Err(Error::Unsupported)
        }
        pub fn read_into(&self, _addr: u64, _buf: &mut [u8]) -> Result<usize> {
            Err(Error::Unsupported)
        }
        pub fn write(&self, _addr: u64, _data: &[u8]) -> Result<()> {
            Err(Error::Unsupported)
        }
        pub fn write_code(&self, _addr: u64, _data: &[u8]) -> Result<()> {
            Err(Error::Unsupported)
        }
        pub fn writable_regions(&self) -> Result<Vec<Region>> {
            Err(Error::Unsupported)
        }
        pub fn module(&self, _name: &str) -> Result<(u64, u64)> {
            Err(Error::Unsupported)
        }

        pub fn module_info(&self, _name: &str) -> Result<ModuleInfo> {
            Err(Error::Unsupported)
        }

        pub fn threads(&self) -> Result<Vec<super::ThreadInfo>> {
            Err(Error::Unsupported)
        }
    }
}

pub use imp::Process;

impl Process {
    /// Attach to the single running game, or say plainly why we cannot.
    pub fn attach() -> Result<Process> {
        Process::attach_exe(crate::GAME_EXE)
    }

    /// Attach to the single running copy of `exe` (another game, such as
    /// the Master Chief Collection: `crate::mcc`).
    pub fn attach_exe(exe: &str) -> Result<Process> {
        let mut found = imp::running(exe)?;
        match found.len() {
            0 => Err(Error::NotRunning(exe.to_string())),
            1 => Process::open(found.remove(0).pid),
            // Two copies means two tag heaps and no way to tell which the player
            // is looking at, so refuse rather than pick.
            n => Err(Error::Ambiguous(n)),
        }
    }
}
