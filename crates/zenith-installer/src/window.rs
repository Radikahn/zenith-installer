//! The window, with nothing but what Windows brings along. Everything in this program that's `unsafe` is here.
//!
//! What it shows and what a click does is in [`screen`](crate::screen). The work is done on another thread, which says
//! what it has to say through a channel and rings with a message.
//!
//! **Windows calls [`answer`] whenever it likes,** also while we're in the middle of calling Windows ourselves. So what
//! the window knows is only borrowed for a moment, and never while a dialog is open. Who comes while it's lent out gets
//! what every window would answer.

use std::cell::RefCell;
use std::collections::HashMap;
use std::env;
use std::ffi::{OsStr, OsString, c_void};
use std::iter::once;
use std::mem;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::process::ExitCode;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{COLOR_BTNFACE, CreateFontIndirectW, DeleteObject, HFONT};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::LibraryLoader::{
    GetModuleHandleW, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows_sys::Win32::System::SystemServices::{SS_NOPREFIX, SS_PATHELLIPSIS};
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR,
    OPENFILENAMEW,
};
use windows_sys::Win32::UI::Controls::{
    ICC_LISTVIEW_CLASSES, ICC_PROGRESS_CLASS, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX, InitCommonControlsEx,
    LVCF_TEXT, LVCOLUMNW, LVIF_TEXT, LVITEMW, LVM_DELETEALLITEMS, LVM_GETNEXTITEM, LVM_INSERTCOLUMNW, LVM_INSERTITEMW,
    LVM_SETCOLUMNWIDTH, LVM_SETEXTENDEDLISTVIEWSTYLE, LVM_SETITEMTEXTW, LVN_ITEMCHANGED, LVNI_SELECTED,
    LVS_EX_FULLROWSELECT, LVS_REPORT, LVS_SHOWSELALWAYS, LVS_SINGLESEL, NMHDR, PBM_SETPOS, PBM_SETRANGE32,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, SystemParametersInfoForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetActiveWindow, GetFocus, IsWindowEnabled, SetFocus,
};
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS, BROWSEINFOW, DragAcceptFiles, DragFinish,
    DragQueryFileW, HDROP, IsUserAnAdmin, SEE_MASK_NOASYNC, SHBrowseForFolderW, SHELLEXECUTEINFOW,
    SHGetPathFromIDListEx, ShellExecuteExW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use zenith_find::RESTORE;

use crate::Program;
use crate::line::{Start, quoted};
use crate::screen::{Around, Ask, Said, Screen, last_place, remember, work};

/// The other thread has said something.
const SAID: u32 = WM_APP + 1;
/// Comes with [`WM_DROPFILES`] if the files are from a program with fewer rights. Windows has no name for it.
const DROPPED_DATA: u32 = 0x49;

/// The parts of the window. The numbers are ours, but for the one of "Install": the Enter key means 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
enum Part {
    Install = 1,
    FolderSays = 100,
    Folder,
    Change,
    ModsSays,
    Mods,
    TakeOut,
    PutBack,
    Restore,
    DropSays,
    Files,
    Details,
    Clear,
    Stop,
    Bar,
    Status,
}

/// In the order in which the Tab key goes through them: the kind, the text, the style.
const PARTS: [(Part, &str, &str, u32); 16] = [
    (Part::FolderSays, "STATIC", "Your game", 0),
    // No `&` means anything in what others wrote.
    (Part::Folder, "STATIC", "", SS_NOPREFIX | SS_PATHELLIPSIS),
    (Part::Change, "BUTTON", "Change…", WS_TABSTOP),
    (Part::ModsSays, "STATIC", "Mods in it", 0),
    (Part::Mods, "SysListView32", "", WS_TABSTOP | WS_BORDER | LVS_REPORT | LVS_SINGLESEL | LVS_SHOWSELALWAYS),
    (Part::TakeOut, "BUTTON", "Take out", WS_TABSTOP),
    (Part::PutBack, "BUTTON", "Put them in again", WS_TABSTOP),
    (Part::Restore, "BUTTON", RESTORE, WS_TABSTOP),
    (Part::DropSays, "STATIC", "", SS_NOPREFIX),
    (Part::Files, "BUTTON", "Choose files…", WS_TABSTOP),
    (Part::Details, "EDIT", "", WS_TABSTOP | WS_BORDER | WS_VSCROLL | (ES_MULTILINE | ES_READONLY) as u32),
    (Part::Clear, "BUTTON", "Clear", WS_TABSTOP),
    (Part::Install, "BUTTON", "Install", WS_TABSTOP | BS_DEFPUSHBUTTON as u32),
    (Part::Stop, "BUTTON", "Stop", WS_TABSTOP),
    (Part::Bar, "msctls_progress32", "", 0),
    (Part::Status, "STATIC", "", SS_NOPREFIX),
];

const COLUMNS: [(&str, i32); 4] = [("Name", 32), ("Version", 13), ("By", 20), ("", 30)];

thread_local! {
    /// There's one window, and only its own thread gets here.
    static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
}

struct Window {
    this: HWND,
    title: &'static str,
    parts: HashMap<Part, HWND>,
    font: HFONT,
    screen: Screen,
    asks: Sender<Ask>,
    said: Receiver<Said>,
    stop: Arc<AtomicBool>,
    /// Somebody wants to close it, and the work has to end first.
    is_closing: bool,
    /// What's written on each part now: writing the same again would flicker, and scroll back to the start.
    written: HashMap<Part, String>,
    listed: Vec<[String; 4]>,
}

/// For a command that was typed: the answer goes to where it was typed, if it doesn't go into a file.
pub fn use_console() {
    // SAFETY: both only take numbers, and nothing here has a console that could get lost.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

/// As administrator this program writes nowhere but in the game's folder.
fn is_admin() -> bool {
    // SAFETY: it only asks.
    unsafe { IsUserAnAdmin() != 0 }
}

pub fn run(program: &'static Program, start: Start) -> ExitCode {
    if is_admin() {
        // Whoever can write into the folder where this program lies can't bring it a library that way.
        // SAFETY: it only takes a number.
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    }
    let Some((this, worker)) = open(program, start) else { return ExitCode::FAILURE };
    // SAFETY: `message` is ours and lives as long as the loop. `this` was made by this thread.
    unsafe {
        let mut message: MSG = mem::zeroed();
        while GetMessageW(&mut message, null_mut(), 0, 0) > 0 {
            if IsDialogMessageW(this, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }
    // Without the window there's nobody left to ask for anything, so the other thread ends. It's not working now: the
    // window only goes when it's done.
    WINDOW.with(|window| window.borrow_mut().take());
    let _ = worker.join();
    ExitCode::SUCCESS
}

fn open(program: &'static Program, start: Start) -> Option<(HWND, JoinHandle<()>)> {
    let class = wide("Zenith.Installer");
    // SAFETY: every pointer goes to something here that lives until the call is over, and Windows copies what it needs.
    // `answer` has the shape that Windows asks for.
    let this = unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_LISTVIEW_CLASSES | ICC_PROGRESS_CLASS | ICC_STANDARD_CLASSES,
        });
        let module = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(answer),
            hInstance: module,
            hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: (COLOR_BTNFACE + 1) as usize as _,
            lpszClassName: class.as_ptr(),
            ..mem::zeroed()
        });
        CreateWindowExW(
            WS_EX_CONTROLPARENT,
            class.as_ptr(),
            wide(program.title).as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            null_mut(),
            null_mut(),
            module,
            null(),
        )
    };
    if this.is_null() {
        return None;
    }
    let (asks, to_do) = channel();
    let (say, said) = channel();
    let stop = Arc::new(AtomicBool::new(false));
    let worker = start_worker(program, this, to_do, say, Arc::clone(&stop));
    let mut window = Window {
        this,
        title: program.title,
        parts: HashMap::new(),
        font: null_mut(),
        screen: Screen::new(None),
        asks,
        said,
        stop,
        is_closing: false,
        written: HashMap::new(),
        listed: Vec::new(),
    };
    window.make_parts();
    window.screen.is_admin = is_admin();
    let Start { into, files } = start;
    let ask = if let Some(folder) = into {
        window.screen.go_on_with(&folder, files)
    } else {
        let around = Around {
            program: env::current_exe().ok(),
            home: env::var_os("USERPROFILE").map(PathBuf::from),
            last: env::var_os("LOCALAPPDATA").and_then(|local| last_place(local.as_ref())),
            stores: None,
        };
        window.screen.find(around, files)
    };
    window.go(ask);
    WINDOW.with(|place| *place.borrow_mut() = Some(window));
    let (width, height) = first_size(this);
    // SAFETY: `this` is our window. Its answers can already find what they need.
    unsafe {
        SetWindowPos(this, null_mut(), 0, 0, width, height, SWP_NOMOVE | SWP_NOZORDER);
        ShowWindow(this, SW_SHOWNORMAL);
    }
    Some((this, worker))
}

/// Does one thing after the other until the window is gone.
fn start_worker(
    program: &'static Program,
    window: HWND,
    to_do: Receiver<Ask>,
    say: Sender<Said>,
    stop: Arc<AtomicBool>,
) -> JoinHandle<()> {
    // A number, because a thread may not have the window itself. It's only for ringing there.
    let window = window as usize;
    let ring = move |said: Said| {
        let _ = say.send(said);
        // SAFETY: a message may come from any thread, and has no pointer in it. If the window is gone, nothing happens.
        unsafe { PostMessageW(window as HWND, SAID, 0, 0) };
    };
    thread::spawn(move || {
        for ask in to_do {
            let mut last = None;
            let mut say = |said: Said| {
                // Thousands of files go by, and the window has more to do than to count them.
                if let Said::Now { what, .. } = &said {
                    let is_news = last.as_ref().is_none_or(|(before, at): &(String, Instant)| {
                        before != what || at.elapsed() > Duration::from_millis(50)
                    });
                    if !is_news {
                        return;
                    }
                    last = Some((what.clone(), Instant::now()));
                }
                ring(said);
            };
            // Each piece of work opens the copy anew and can be stopped anywhere, so nothing is half done afterwards.
            if catch_unwind(AssertUnwindSafe(|| work(program, ask, &stop, &mut say))).is_err() {
                let sorry = "Something in this program went wrong. Your game isn't harmed: start this once more, and it \
                             tidies up.";
                ring(Said::Done(vec![sorry.to_owned()]));
            }
        }
    })
}

/// Everything that Windows wants to know from the window, or tell it.
///
/// # Safety
/// Only Windows calls it, with what belongs to each message.
unsafe extern "system" fn answer(this: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    match message {
        WM_COMMAND if first >> 16 == BN_CLICKED as usize => click((first & 0xffff) as u16),
        WM_NOTIFY => {
            // SAFETY: with this message comes a pointer to one of these, for as long as the message lasts.
            let about = unsafe { &*(second as *const NMHDR) };
            if about.code == LVN_ITEMCHANGED {
                with(Window::refresh);
            }
        }
        WM_DROPFILES => {
            let files = files_in(first as HDROP);
            act(|screen| screen.drop_files(files));
        }
        SAID => {
            if with(Window::hear) == Some(true) {
                // SAFETY: it's our window, and nothing is borrowed now.
                unsafe { DestroyWindow(this) };
            } else {
                ask_for_rights(this);
                keep_the_keyboard(this);
            }
        }
        WM_SIZE => {
            with(Window::lay_out);
        }
        WM_GETMINMAXINFO => {
            // SAFETY: with this message comes a pointer to one of these, for as long as the message lasts.
            let limits = unsafe { &mut *(second as *mut MINMAXINFO) };
            limits.ptMinTrackSize.x = scaled(this, 480);
            limits.ptMinTrackSize.y = scaled(this, 460);
        }
        WM_DPICHANGED => {
            with(Window::take_font);
            // SAFETY: with this message comes a pointer to where the window should be now.
            unsafe {
                let RECT { left, top, right, bottom } = *(second as *const RECT);
                SetWindowPos(this, null_mut(), left, top, right - left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            with(Window::lay_out);
        }
        WM_SETFOCUS => keep_the_keyboard(this),
        WM_CLOSE => {
            if with(Window::may_close) != Some(false) {
                // SAFETY: it's our window, and nothing is borrowed now.
                unsafe { DestroyWindow(this) };
            }
        }
        // SAFETY: it only takes a number.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: what we got is passed on as it is.
        _ => return unsafe { DefWindowProcW(this, message, first, second) },
    }
    0
}

/// Gives nothing if the window isn't ready yet, or if we're called from the middle of something.
fn with<R>(what: impl FnOnce(&mut Window) -> R) -> Option<R> {
    WINDOW.with(|window| window.try_borrow_mut().ok()?.as_mut().map(what))
}

/// Keys go to one of the parts. If that one has just gone, or can't be pressed any more, they'd go nowhere.
fn keep_the_keyboard(this: HWND) {
    // SAFETY: these only ask about windows, whether there are any or not.
    let is_lost = unsafe {
        let now = GetFocus();
        GetActiveWindow() == this
            && (now.is_null() || now == this || IsWindowEnabled(now) == 0 || IsWindowVisible(now) == 0)
    };
    if let (true, Some(part)) = (is_lost, with(|window| window.parts[&window.first_part()])) {
        // SAFETY: a part of our window, and nothing is borrowed now.
        unsafe { SetFocus(part) };
    }
}

/// Somebody did something, and maybe that starts some work.
fn act(what: impl FnOnce(&mut Screen) -> Option<Ask>) {
    with(|window| {
        let ask = what(&mut window.screen);
        window.go(ask);
    });
    if let Some(this) = with(|window| window.this) {
        keep_the_keyboard(this);
    }
}

fn click(number: u16) {
    let is = |part: Part| part as u16 == number;
    if is(Part::Change) {
        let Some(this) = with(|window| window.this) else { return };
        // Nothing is borrowed while the dialog is open: messages for the window still come.
        if let Some(folder) = ask_for_folder(this) {
            act(|screen| screen.choose(&folder));
            remember_the_place();
        }
    } else if is(Part::Files) {
        let Some(this) = with(|window| window.this) else { return };
        let files = ask_for_files(this);
        if !files.is_empty() {
            act(|screen| screen.drop_files(files));
        }
    } else if is(Part::TakeOut) {
        if let Some(chosen) = with(|window| window.chosen()).flatten() {
            act(|screen| screen.take_out(chosen));
        }
    } else if is(Part::PutBack) {
        act(Screen::put_back);
    } else if is(Part::Restore) {
        if asks(|screen| screen.before_restore(), MB_YESNO | MB_ICONQUESTION) {
            act(Screen::restore);
        }
    } else if is(Part::Install) {
        let is_first = with(|window| window.screen.before_install().is_some()) == Some(true);
        if is_first && !asks(|screen| screen.before_install(), MB_OKCANCEL | MB_ICONINFORMATION) {
            return;
        }
        act(|screen| {
            screen.is_fine();
            screen.install()
        });
    } else if is(Part::Clear) {
        act(|screen| {
            screen.clear();
            None
        });
    } else if is(Part::Stop) {
        with(Window::stop_work);
    }
}

fn remember_the_place() {
    let place = with(|window| window.screen.place().cloned()).flatten();
    if let (Some(place), Some(local), false) = (place, env::var_os("LOCALAPPDATA"), is_admin()) {
        remember(local.as_ref(), &place);
    }
}

/// Whether somebody says yes to it. No if there's nothing to ask.
fn asks(what: impl FnOnce(&Screen) -> Option<String>, style: MESSAGEBOX_STYLE) -> bool {
    let Some((this, title, Some(says))) = with(|window| (window.this, window.title, what(&window.screen))) else {
        return false;
    };
    confirm(this, title, &says, style)
}

/// Nothing may be borrowed while it's open: messages for the window still come.
fn confirm(owner: HWND, title: &str, says: &str, style: MESSAGEBOX_STYLE) -> bool {
    // SAFETY: both texts live until the call is over.
    let answer = unsafe { MessageBoxW(owner, wide(says).as_ptr(), wide(title).as_ptr(), style) };
    answer == IDOK || answer == IDYES
}

/// If it turned out that only an administrator may do it, and somebody wants that, this program starts itself once more
/// and goes. What it needs to know comes with it, and in no file.
fn ask_for_rights(this: HWND) {
    let Some((title, Some(rights))) = with(|window| (window.title, window.screen.asks_for_rights())) else { return };
    let Ok(program) = env::current_exe() else { return };
    if !confirm(this, title, &rights.says, MB_YESNO | MB_ICONQUESTION) {
        return;
    }
    remember_the_place();
    let path = |text: &OsStr| -> Vec<u16> { text.encode_wide().chain(once(0)).collect() };
    let (verb, program, words) = (wide("runas"), path(program.as_os_str()), path(&quoted(&rights.words)));
    // SAFETY: all texts live until the call is over, and it's over before this goes on: that's what the mask says.
    let is_started = unsafe {
        ShellExecuteExW(&mut SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOASYNC,
            hwnd: this,
            lpVerb: verb.as_ptr(),
            lpFile: program.as_ptr(),
            lpParameters: words.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..mem::zeroed()
        })
    };
    // Whoever says no to Windows then is still here, with everything as it was.
    if is_started != 0 {
        // SAFETY: it's our window, and nothing is borrowed now.
        unsafe { DestroyWindow(this) };
    }
}

impl Window {
    fn make_parts(&mut self) {
        for (part, kind, text, style) in PARTS {
            // SAFETY: the texts live until the call is over. The number of a part goes where a menu would, as Windows
            // wants it for a part of a window.
            let made = unsafe {
                CreateWindowExW(
                    0,
                    wide(kind).as_ptr(),
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | style,
                    0,
                    0,
                    0,
                    0,
                    self.this,
                    part as u16 as usize as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                )
            };
            self.parts.insert(part, made);
        }
        self.tell(Part::Mods, LVM_SETEXTENDEDLISTVIEWSTYLE, 0, LVS_EX_FULLROWSELECT as isize);
        for (number, (title, _)) in COLUMNS.iter().enumerate() {
            let mut title = wide(title);
            // SAFETY: zero is a fine value for each field of it.
            let column = LVCOLUMNW { mask: LVCF_TEXT, pszText: title.as_mut_ptr(), ..unsafe { mem::zeroed() } };
            self.tell(Part::Mods, LVM_INSERTCOLUMNW, number, &raw const column as isize);
        }
        self.tell(Part::Bar, PBM_SETRANGE32, 0, 1000);
        if is_admin() {
            // Windows keeps what comes from programs with fewer rights away, and the Explorer is one. This may not be enough
            // for it, so the window doesn't promise it. A list of files does no harm: nothing goes in before somebody presses
            // a button here.
            for message in [WM_DROPFILES, WM_COPYDATA, DROPPED_DATA] {
                // SAFETY: our window, and numbers. Nobody asks what it was before.
                unsafe { ChangeWindowMessageFilterEx(self.this, message, MSGFLT_ALLOW, null_mut()) };
            }
        }
        self.take_font();
    }

    /// Sends a part a message. What `second` points to, if it's a pointer, has to live until this returns: a message to
    /// a window of the same thread is over then.
    fn tell(&self, part: Part, message: u32, first: usize, second: isize) -> isize {
        // SAFETY: the parts live as long as the window, and all callers are above and below: they pass numbers, or a
        // pointer to something of the kind that belongs to the message and that they still have.
        unsafe { SendMessageW(self.parts[&part], message, first, second) }
    }

    /// The one that Windows uses for its own messages, as large as this screen needs it.
    fn take_font(&mut self) {
        // SAFETY: Windows writes as much into `about` as its own size says. The old font is only deleted once no part has
        // it any more.
        unsafe {
            let mut about: NONCLIENTMETRICSW = mem::zeroed();
            about.cbSize = size_of::<NONCLIENTMETRICSW>() as u32;
            let dpi = GetDpiForWindow(self.this);
            let got = SystemParametersInfoForDpi(
                SPI_GETNONCLIENTMETRICS,
                about.cbSize,
                (&raw mut about).cast::<c_void>(),
                0,
                dpi,
            );
            if got == 0 {
                return;
            }
            let font = CreateFontIndirectW(&about.lfMessageFont);
            for part in self.parts.keys() {
                self.tell(*part, WM_SETFONT, font as usize, 1);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            self.font = font;
        }
    }

    fn lay_out(&mut self) {
        // SAFETY: `inside` is ours, and Windows writes one into it.
        let inside = unsafe {
            let mut inside: RECT = mem::zeroed();
            GetClientRect(self.this, &mut inside);
            inside
        };
        let by = |length: i32| scaled(self.this, length);
        let (edge, gap, line, button) = (by(14), by(8), by(18), by(28));
        let (width, right) = (inside.right - 2 * edge, inside.right - edge);
        // The list and the large field share what the rest leaves.
        let rest = inside.bottom - 2 * edge - 4 * line - 4 * button - by(10) - 8 * gap;
        let (list, field) = (rest * 2 / 5, rest - rest * 2 / 5);
        let mut top = edge;
        let mut place = |part: Part, left: i32, wide: i32, high: i32, down: i32| {
            // SAFETY: a part of our window, and numbers.
            unsafe {
                SetWindowPos(self.parts[&part], null_mut(), left, top, wide, high, SWP_NOZORDER | SWP_NOACTIVATE)
            };
            top += down;
        };
        let small = by(120);
        place(Part::FolderSays, edge, width - small - gap, line, line);
        place(Part::Change, right - small, small, button, by(2));
        place(Part::Folder, edge, width - small - gap, line, button + gap);
        place(Part::ModsSays, edge, width, line, line);
        place(Part::Mods, edge, width, list, list + gap);
        place(Part::TakeOut, edge, small, button, 0);
        place(Part::PutBack, edge + small + gap, by(140), button, 0);
        place(Part::Restore, right - by(150), by(150), button, button + gap);
        place(Part::DropSays, edge, width - small - gap, line, 0);
        place(Part::Files, right - small, small, button, button + gap);
        place(Part::Details, edge, width, field, field + gap);
        place(Part::Clear, edge, small, button, 0);
        place(Part::Install, right - by(150), by(150), button, 0);
        place(Part::Stop, right - by(150), by(150), button, button + gap);
        place(Part::Bar, edge, width, by(10), by(10) + gap);
        place(Part::Status, edge, width, 2 * line, 0);
        for (number, (_, share)) in COLUMNS.iter().enumerate() {
            self.tell(Part::Mods, LVM_SETCOLUMNWIDTH, number, (width * share / 100) as isize);
        }
    }

    /// Hands work to the other thread.
    fn go(&mut self, ask: Option<Ask>) {
        if let Some(ask) = ask {
            self.stop.store(false, Ordering::Relaxed);
            let _ = self.asks.send(ask);
        }
        self.refresh();
    }

    fn stop_work(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.screen.stop();
        self.refresh();
    }

    /// Whether the window can go now, because somebody wanted that while it worked.
    fn hear(&mut self) -> bool {
        while let Ok(said) = self.said.try_recv() {
            self.screen.hear(said);
        }
        let ask = if self.is_closing { None } else { self.screen.go_on() };
        self.go(ask);
        self.is_closing && !self.screen.is_busy()
    }

    fn may_close(&mut self) -> bool {
        if self.screen.is_busy() {
            self.is_closing = true;
            self.stop_work();
        }
        !self.screen.is_busy()
    }

    /// Brings what's to see up to date.
    fn refresh(&mut self) {
        let is_busy = self.screen.is_busy();
        self.fill_list();
        for (part, text) in [
            (Part::Folder, self.screen.folder()),
            (Part::DropSays, self.screen.files_say().to_owned()),
            (Part::Details, self.screen.details()),
            (Part::Install, self.screen.install_says()),
            (Part::Status, self.screen.status.clone()),
        ] {
            if self.written.get(&part) != Some(&text) {
                // SAFETY: the text lives until the call is over, and Windows copies it.
                unsafe { SetWindowTextW(self.parts[&part], wide(&text.replace('\n', "\r\n")).as_ptr()) };
                self.written.insert(part, text);
            }
        }
        self.tell(Part::Bar, PBM_SETPOS, self.screen.bar.unwrap_or(0) as usize, 0);
        let can_take_out = !is_busy && self.chosen().is_some();
        for (part, is_shown, is_on) in [
            (Part::Change, true, !is_busy),
            (Part::TakeOut, true, can_take_out),
            (Part::PutBack, self.screen.can_put_back(), true),
            (Part::Restore, self.screen.has_restore(), self.screen.can_restore()),
            (Part::Files, true, !is_busy),
            (Part::Clear, self.screen.can_clear(), true),
            (Part::Install, !is_busy, self.screen.can_install()),
            (Part::Stop, is_busy, self.screen.can_stop()),
        ] {
            // SAFETY: a part of our window, and numbers.
            unsafe {
                EnableWindow(self.parts[&part], is_on.into());
                ShowWindow(self.parts[&part], if is_shown { SW_SHOWNA } else { SW_HIDE });
            }
        }
        // SAFETY: our window, and a number. While it works, the pointer says that nothing can be dropped.
        unsafe { DragAcceptFiles(self.this, (!is_busy).into()) };
    }

    fn fill_list(&mut self) {
        let lines: Vec<_> = self.screen.mods.iter().map(Screen::line).collect();
        if lines == self.listed {
            return;
        }
        self.tell(Part::Mods, LVM_DELETEALLITEMS, 0, 0);
        for (number, line) in lines.iter().enumerate() {
            for (column, text) in line.iter().enumerate() {
                let mut text = wide(text);
                let item = LVITEMW {
                    mask: LVIF_TEXT,
                    iItem: number as i32,
                    iSubItem: column as i32,
                    pszText: text.as_mut_ptr(),
                    // SAFETY: zero is a fine value for each field of it.
                    ..unsafe { mem::zeroed() }
                };
                let message = if column == 0 { LVM_INSERTITEMW } else { LVM_SETITEMTEXTW };
                self.tell(Part::Mods, message, if column == 0 { 0 } else { number }, &raw const item as isize);
            }
        }
        self.listed = lines;
    }

    /// The line of the list that's chosen.
    fn chosen(&self) -> Option<usize> {
        usize::try_from(self.tell(Part::Mods, LVM_GETNEXTITEM, usize::MAX, LVNI_SELECTED as isize)).ok()
    }

    /// Where the keyboard should be.
    fn first_part(&self) -> Part {
        match (self.screen.is_busy(), self.screen.place()) {
            // Not on "Stop", or whoever presses Enter twice stops what they've just begun.
            (true, _) => Part::Details,
            (false, None) => Part::Change,
            (false, Some(_)) if self.screen.can_install() => Part::Install,
            (false, Some(_)) => Part::Files,
        }
    }
}

// ---- what Windows is asked ---------------------------------------------------------------------

/// As long as this many points are on the window's screen.
fn scaled(window: HWND, length: i32) -> i32 {
    // SAFETY: it only takes the window.
    let dpi = unsafe { GetDpiForWindow(window) };
    length * i32::try_from(dpi).unwrap_or(96).max(96) / 96
}

/// As large as is comfortable, but not larger than the screen.
fn first_size(window: HWND) -> (i32, i32) {
    // SAFETY: Windows writes one RECT, and this is one.
    let free = unsafe {
        let mut free: RECT = mem::zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut free).cast::<c_void>(), 0);
        free
    };
    let (width, height) = (scaled(window, 600), scaled(window, 680));
    let (most_wide, most_high) = (free.right - free.left, free.bottom - free.top);
    if most_wide <= 0 || most_high <= 0 { (width, height) } else { (width.min(most_wide), height.min(most_high)) }
}

fn files_in(dropped: HDROP) -> Vec<PathBuf> {
    // SAFETY: `dropped` came with the message and is ours until `DragFinish`. Each time Windows gets a buffer with its
    // size, and one more than it said for the zero at the end.
    unsafe {
        let count = DragQueryFileW(dropped, u32::MAX, null_mut(), 0);
        let files = (0..count).map(|number| {
            let mut path = vec![0; DragQueryFileW(dropped, number, null_mut(), 0) as usize + 1];
            DragQueryFileW(dropped, number, path.as_mut_ptr(), path.len() as u32);
            path_of(&path)
        });
        let files = files.collect();
        DragFinish(dropped);
        files
    }
}

fn ask_for_folder(owner: HWND) -> Option<PathBuf> {
    let says =
        wide("Choose the folder with your game: NFS13.exe is in it. Or the one that \"Zenith with friends\" made.");
    let mut path = vec![0; 32_768];
    // SAFETY: what's pointed to lives until each call is over, and `path` is as long as we say. Whoever asks has to free
    // what the first one gives, and nobody uses it afterwards.
    unsafe {
        let chosen = SHBrowseForFolderW(&BROWSEINFOW {
            hwndOwner: owner,
            lpszTitle: says.as_ptr(),
            ulFlags: BIF_NEWDIALOGSTYLE | BIF_NONEWFOLDERBUTTON | BIF_RETURNONLYFSDIRS,
            ..mem::zeroed()
        });
        if chosen.is_null() {
            return None;
        }
        let got = SHGetPathFromIDListEx(chosen, path.as_mut_ptr(), path.len() as u32, 0);
        CoTaskMemFree(chosen.cast::<c_void>());
        (got != 0).then(|| path_of(&path))
    }
}

fn ask_for_files(owner: HWND) -> Vec<PathBuf> {
    let kinds = wide("Mods (*.zmod, *.zip)\0*.zmod;*.zip\0All files\0*.*\0");
    let mut chosen = vec![0; 32_768];
    // SAFETY: what's pointed to lives until the call is over, and `chosen` is as long as we say. An empty field stands
    // for what's usual.
    let got = unsafe {
        GetOpenFileNameW(&mut OPENFILENAMEW {
            lStructSize: size_of::<OPENFILENAMEW>() as u32,
            hwndOwner: owner,
            lpstrFilter: kinds.as_ptr(),
            lpstrFile: chosen.as_mut_ptr(),
            nMaxFile: chosen.len() as u32,
            Flags: OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
            ..mem::zeroed()
        })
    };
    if got == 0 {
        return Vec::new();
    }
    // One file is a whole path. More are their folder and then each name, with a zero after each and one more at the end.
    let mut parts = chosen.split(|sign| *sign == 0).take_while(|part| !part.is_empty()).map(path_of);
    let first = parts.next().unwrap_or_default();
    let names: Vec<_> = parts.map(|name| first.join(name)).collect();
    if names.is_empty() { vec![first] } else { names }
}

/// A text as Windows wants it, with a zero at its end.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(once(0)).collect()
}

/// What Windows wrote, up to the first zero.
fn path_of(text: &[u16]) -> PathBuf {
    let end = text.iter().position(|sign| *sign == 0).unwrap_or(text.len());
    OsString::from_wide(&text[..end]).into()
}

#[cfg(test)]
mod tests;
