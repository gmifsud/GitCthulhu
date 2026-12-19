//! How pack files are mapped. Windows reserves the whole size of a copy-on-write mapping against
//! the page file, so a repository with 1.9 GB of packs cost 1.9 GB for each history walk kept open
//! (5.4 GB with six). `vendor/gix-pack` maps them read-only instead; these ask Windows itself.

use super::*;

use std::ffi::c_void;

#[repr(C)]
struct Region {
    base: *mut c_void,
    allocation: *mut c_void,
    allocation_protect: u32,
    partition: u16,
    size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn VirtualQuery(address: *const c_void, region: *mut Region, size: usize) -> usize;
    fn K32GetMappedFileNameW(process: *mut c_void, address: *const c_void, name: *mut u16, size: u32) -> u32;
}

const MEM_MAPPED: u32 = 0x40000;
const PAGE_READONLY: u32 = 0x02;

/// Every file under a folder named `folder` that this process has mapped, and how it asked for it.
/// Other tests run in the same process, so only a name no other test has is looked for.
fn mapped_under(folder: &str) -> Vec<(String, u32)> {
    let mut found = Vec::new();
    let mut at = std::ptr::null::<c_void>();
    loop {
        let mut region = std::mem::MaybeUninit::<Region>::zeroed();
        // SAFETY: both calls only read this process's own address map into buffers of the sizes given.
        let region = unsafe {
            if VirtualQuery(at, region.as_mut_ptr(), std::mem::size_of::<Region>()) == 0 {
                return found;
            }
            region.assume_init()
        };
        if region.kind == MEM_MAPPED && region.base == region.allocation {
            let mut name = [0u16; 1024];
            // SAFETY: as above.
            let length = unsafe { K32GetMappedFileNameW(GetCurrentProcess(), region.base, name.as_mut_ptr(), 1024) };
            let name = String::from_utf16_lossy(&name[..length as usize]);
            if name.contains(folder) {
                found.push((name, region.allocation_protect));
            }
        }
        at = (region.base as usize + region.size) as *const c_void;
    }
}

#[test]
fn an_open_history_walk_reserves_no_memory_for_the_packs() {
    let fixture = TestRepo::new();
    for number in 0..4 {
        fixture.commit("change", &[("a.txt", &format!("{number}\n"))], number);
    }
    git_in(fixture.workdir(), &["repack", "-a", "-d", "-q"]);
    let folder = fixture.workdir().file_name().expect("a folder name").to_string_lossy().into_owned();

    let mut walk = fixture.adapter().log_cursor(Vec::new()).expect("a walk");
    assert_eq!(walk.next_page(1).expect("a page").len(), 1);

    let mapped = mapped_under(&folder);
    assert!(mapped.iter().any(|(name, _)| name.ends_with(".pack")), "the walk reads from a pack: {mapped:?}");
    for (name, protect) in &mapped {
        if name.contains(r"\objects\pack\") {
            assert_eq!(*protect, PAGE_READONLY, "{name} is mapped copy-on-write: its whole size is reserved");
        }
    }

    drop(walk);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !mapped_under(&folder).is_empty() {
        assert!(std::time::Instant::now() < deadline, "a dropped walk lets go of the packs");
        std::thread::yield_now();
    }
}
