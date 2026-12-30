//! The window itself, under Windows: files dropped into it, and its buttons pressed.

#[path = "../../tests/a_copy/mod.rs"]
mod a_copy;
#[path = "../../../zenith-pack/tests/made_up/mod.rs"]
mod made_up;

use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Controls::{LVIF_STATE, LVIS_SELECTED, LVM_GETITEMCOUNT, LVM_SETITEMSTATE};
use windows_sys::Win32::UI::Shell::DROPFILES;

use super::*;
use a_copy::{a_copy, words};

/// What the Explorer hands over when files are let go above a window.
fn dropped(files: &[&Path]) -> WPARAM {
    let names: Vec<u16> =
        files.iter().flat_map(|file| file.as_os_str().encode_wide().chain(once(0))).chain(once(0)).collect();
    let start = size_of::<DROPFILES>();
    // SAFETY: the block is as large as what's written into it, and whoever gets the message frees it.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, start + names.len() * 2);
        let to = GlobalLock(block).cast::<u8>();
        assert!(!to.is_null());
        let about = DROPFILES { pFiles: start as u32, fWide: 1, ..mem::zeroed() };
        to.cast::<DROPFILES>().write_unaligned(about);
        to.add(start).copy_from_nonoverlapping(names.as_ptr().cast::<u8>(), names.len() * 2);
        GlobalUnlock(block);
        block as WPARAM
    }
}

/// Goes on as the window does, until the work is done.
fn wait() {
    let end = Instant::now() + Duration::from_secs(60);
    while with(|window| window.screen.is_busy()) == Some(true) {
        assert!(Instant::now() < end, "it's never done");
        // SAFETY: `message` is ours.
        unsafe {
            let mut message: MSG = mem::zeroed();
            if GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&message);
            }
        }
    }
}

fn press(this: HWND, part: Part) {
    // SAFETY: a part of our window, and numbers. It's the same message as after a click.
    unsafe {
        let button = GetDlgItem(this, i32::from(part as u16));
        assert_ne!(IsWindowEnabled(button), 0, "{part:?} can't be pressed");
        assert_ne!(GetWindowLongPtrW(button, GWL_STYLE) as u32 & WS_VISIBLE, 0, "{part:?} isn't there");
        SendMessageW(button, BM_CLICK, 0, 0);
    }
}

fn written(this: HWND, part: Part) -> String {
    let mut text = vec![0; 10_000];
    // SAFETY: `text` is as long as we say.
    unsafe { GetDlgItemTextW(this, i32::from(part as u16), text.as_mut_ptr(), text.len() as i32) };
    path_of(&text).to_string_lossy().into_owned()
}

fn lines() -> isize {
    with(|window| window.tell(Part::Mods, LVM_GETITEMCOUNT, 0, 0)).unwrap()
}

#[test]
fn files_are_dropped_and_buttons_pressed() {
    let copy = a_copy();
    let (one, two) =
        (copy.drops("a mod.zmod", &words("One & all", 1, "")), copy.drops("b mod.zmod", &words("Two", 2, "")));
    let (this, worker) = open(&crate::PROGRAM, Start { into: Some(copy.root().to_owned()), files: vec![] }).unwrap();
    wait();
    assert_eq!(written(this, Part::Folder), copy.place().shown());
    // SAFETY: it only asks about a part of our window.
    let style = unsafe { GetWindowLongPtrW(GetDlgItem(this, i32::from(Part::Restore as u16)), GWL_STYLE) };
    assert_eq!(style as u32 & WS_VISIBLE, 0, "that's only for somebody's own game");
    // SAFETY: our window, and a block that's meant for it.
    unsafe { SendMessageW(this, WM_DROPFILES, dropped(&[&one, &two]), 0) };
    wait();
    let says = written(this, Part::Details);
    assert!(says.contains("One & all, version") && says.contains("Two, version"), "{says}");
    assert_eq!(written(this, Part::Install), "Install 2 mods");
    assert_eq!(lines(), 0);
    press(this, Part::Install);
    wait();
    assert_eq!(lines(), 2, "{}", written(this, Part::Details));

    let choice = LVITEMW {
        mask: LVIF_STATE,
        state: LVIS_SELECTED,
        stateMask: LVIS_SELECTED,
        // SAFETY: zero is a fine value for each field of it.
        ..unsafe { mem::zeroed() }
    };
    let list = with(|window| window.parts[&Part::Mods]).unwrap();
    // SAFETY: a part of our window, and what belongs to this message.
    unsafe { SendMessageW(list, LVM_SETITEMSTATE, 0, &raw const choice as isize) };
    press(this, Part::TakeOut);
    wait();
    assert_eq!(lines(), 1, "{}", written(this, Part::Details));
    assert_eq!(with(|window| window.screen.mods[0].title.clone()).unwrap(), "Two");

    // SAFETY: our window.
    unsafe { SendMessageW(this, WM_CLOSE, 0, 0) };
    // SAFETY: it only asks.
    assert_eq!(unsafe { IsWindow(this) }, 0);
    WINDOW.with(|window| window.borrow_mut().take());
    worker.join().unwrap();
}
