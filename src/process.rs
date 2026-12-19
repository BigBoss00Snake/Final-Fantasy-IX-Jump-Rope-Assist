//! Read-only access to another running program.
//! It is opened with the rights to look (query, read) and nothing else: this program cannot write to the game, press a
//! button or change anything in it.
use std::{ffi::c_void, mem};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE},
    System::{
        Diagnostics::{
            Debug::ReadProcessMemory,
            ToolHelp::{CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPMODULE, TH32CS_SNAPPROCESS},
        },
        Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQueryEx},
        Threading::{OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ},
    },
};

pub struct Process(HANDLE, u32);
unsafe impl Send for Process {}
impl Drop for Process {
    fn drop(&mut self) { unsafe { CloseHandle(self.0) }; }
}

#[allow(dead_code)]
pub struct Region { pub base: usize, pub size: usize }

impl Process {
    pub fn find(part: &str) -> Option<Process> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE { return None; }
            let mut e: PROCESSENTRY32W = mem::zeroed();
            e.dwSize = mem::size_of::<PROCESSENTRY32W>() as u32;
            let mut ok = Process32FirstW(snap, &mut e);
            let mut found = None;
            while ok != 0 {
                let end = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
                if String::from_utf16_lossy(&e.szExeFile[..end]).to_lowercase().contains(part) {
                    let h = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, e.th32ProcessID);
                    if !h.is_null() { found = Some(Process(h, e.th32ProcessID)); break; }
                }
                ok = Process32NextW(snap, &mut e);
            }
            CloseHandle(snap);
            found
        }
    }
    /// Where one of its libraries is loaded.
    #[allow(dead_code)]
    pub fn module(&self, name: &str) -> Option<usize> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, self.1);
            if snap == INVALID_HANDLE_VALUE { return None; }
            let mut e: MODULEENTRY32W = mem::zeroed();
            e.dwSize = mem::size_of::<MODULEENTRY32W>() as u32;
            let (mut ok, mut found) = (Module32FirstW(snap, &mut e), None);
            while ok != 0 && found.is_none() {
                let end = e.szModule.iter().position(|c| *c == 0).unwrap_or(0);
                if String::from_utf16_lossy(&e.szModule[..end]).eq_ignore_ascii_case(name) { found = Some(e.modBaseAddr as usize); }
                ok = Module32NextW(snap, &mut e);
            }
            CloseHandle(snap);
            found
        }
    }
    #[allow(dead_code)]
    pub fn id(&self) -> u32 { self.1 }
    pub fn read(&self, addr: usize, buf: &mut [u8]) -> bool {
        let mut n = 0usize;
        unsafe { ReadProcessMemory(self.0, addr as *const c_void, buf.as_mut_ptr().cast(), buf.len(), &mut n) != 0 && n == buf.len() }
    }
    #[allow(dead_code)]
    pub fn regions(&self) -> Vec<Region> {
        let (mut v, mut a) = (Vec::new(), 0usize);
        loop {
            let mut m: MEMORY_BASIC_INFORMATION = unsafe { mem::zeroed() };
            if unsafe { VirtualQueryEx(self.0, a as *const c_void, &mut m, mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 { break; }
            if m.State == MEM_COMMIT && m.Protect & (PAGE_NOACCESS | PAGE_GUARD) == 0 {
                v.push(Region { base: m.BaseAddress as usize, size: m.RegionSize });
            }
            let next = m.BaseAddress as usize + m.RegionSize;
            if next <= a { break; }
            a = next;
        }
        v
    }
}
