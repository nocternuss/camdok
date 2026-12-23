//! The badges apps put on their taskbar buttons through Windows'
//! notification platform (issue #74): the unread count of Outlook and other
//! web apps installed from Edge, Telegram (Unigram), WhatsApp... Unlike the
//! overlay icons of Teams or Slack (see `taskband`), these never reach a
//! window of ours: an app sends them to Windows as `<badge value="7"/>`, even
//! while it is closed, and Windows keeps them in its notification database.
//!
//! Windows has no API to read another app's badge, so the database is read
//! as the taskbar's own data: read-only, with the SQLite library Windows
//! ships (`winsqlite3.dll`), only the badge rows. Notification text is read
//! by [`recent`] alone, while the notch's notifications tab is open.
//! A background thread asks once a second whether anything was written
//! (`PRAGMA data_version`, a few microseconds) and reads the badges again
//! only then. If the database cannot be read (another Windows version, a
//! schema change), there are simply no such badges.

use std::{
    collections::{HashMap, HashSet},
    ffi::{CString, c_char, c_int, c_void},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicI64, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::{
    UI::Notifications::ToastNotificationManager,
    Win32::{
        Foundation::{HMODULE, HWND, LPARAM, WPARAM},
        System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW},
        UI::WindowsAndMessaging::PostMessageW,
    },
    core::{HSTRING, PCSTR, w},
};

/// How often the thread asks whether the database changed.
const CHECK_EVERY: Duration = Duration::from_secs(1);

/// What an app's badge shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    /// An unread count, more than zero.
    Count(u32),
    /// A glyph without a number (new message, alert...): shown as a dot.
    Dot,
}

impl Badge {
    /// The text in the badge: the count, or `99+`; nothing for a dot.
    #[must_use]
    pub fn text(self) -> String {
        match self {
            Self::Count(count) if count > 99 => "99+".to_owned(),
            Self::Count(count) => count.to_string(),
            Self::Dot => String::new(),
        }
    }
}

/// Reads a badge payload (`<badge value="7"/>`). Zero, `none` or no value
/// mean no badge.
#[must_use]
pub fn parse(payload: &str) -> Option<Badge> {
    let start = payload.find("value=")? + "value=".len();
    let quote = payload[start..].chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let value = &payload[start + 1..];
    let value = &value[..value.find(quote)?];
    match value.trim() {
        "" | "none" => None,
        number if number.bytes().all(|byte| byte.is_ascii_digit()) => {
            // Too long a number still means "many".
            let count = number.parse::<u32>().unwrap_or(u32::MAX);
            (count > 0).then_some(Badge::Count(count))
        }
        _ => Some(Badge::Dot),
    }
}

/// Active toast notifications currently held by Windows Notification Center.
/// Only aggregate count and latest id are read, never notification text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToastSummary {
    pub count: u32,
    pub latest_id: i64,
}

/// Whether the notification bell should show an unread indicator: there is at
/// least one active toast newer than the last one seen when opening the panel.
#[must_use]
pub const fn has_unread_toasts(summary: ToastSummary, seen_id: i64) -> bool {
    summary.count > 0 && summary.latest_id > seen_id
}

/// A notification still in Windows' notification centre.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    /// AppUserModelID of the sender, and its name.
    pub app: String,
    pub name: String,
    pub title: String,
    pub body: String,
    /// Minutes since it arrived.
    pub minutes: u32,
}

/// The latest `limit` notifications, newest first. Nothing is kept.
///
/// Requires COM to be initialized on the calling thread.
#[must_use]
pub fn recent(limit: usize) -> Vec<Toast> {
    database_path()
        .and_then(|path| Database::open(&path))
        .and_then(|database| database.recent(limit))
        .unwrap_or_default()
}

/// The lines of a toast: every `<text>` of its first binding, except the
/// small print about where it came from.
fn toast_lines(payload: &str) -> Vec<String> {
    let binding = payload.find("<binding").map_or("", |at| &payload[at..]);
    let mut rest = &binding[..binding.find("</binding>").unwrap_or(binding.len())];
    let mut lines = Vec::new();
    while let Some(at) = rest.find("<text") {
        rest = &rest[at..];
        let Some(open) = rest.find('>') else { break };
        let tag = &rest[..open];
        rest = &rest[open + 1..];
        if tag.ends_with('/') {
            continue;
        }
        let Some(close) = rest.find("</text>") else {
            break;
        };
        let line = unescape(&rest[..close]);
        rest = &rest[close..];
        if !line.is_empty() && !tag.contains("attribution") {
            lines.push(line);
        }
    }
    lines
}

/// XML text as plain text on one line.
fn unescape(text: &str) -> String {
    let text = text.trim();
    let text = text
        .strip_prefix("<![CDATA[")
        .and_then(|text| text.strip_suffix("]]>"))
        .map_or_else(
            || {
                let mut plain = String::with_capacity(text.len());
                let mut rest = text;
                while let Some(at) = rest.find('&') {
                    plain.push_str(&rest[..at]);
                    rest = &rest[at..];
                    let end = rest.find(';').unwrap_or(0);
                    match rest.get(1..end).and_then(entity) {
                        Some(letter) => {
                            plain.push(letter);
                            rest = &rest[end + 1..];
                        }
                        None => {
                            plain.push('&');
                            rest = &rest[1..];
                        }
                    }
                }
                plain + rest
            },
            str::to_owned,
        );
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn entity(name: &str) -> Option<char> {
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

#[derive(Default, PartialEq, Eq)]
struct Snapshot {
    badges: HashMap<String, Badge>,
    toasts: ToastSummary,
}

/// Watches the badges and active toasts in the background; tells `window` with
/// `message` whenever either changes.
pub struct Watch {
    snapshot: Arc<Mutex<Snapshot>>,
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Watch {
    /// `None` when the database cannot be read here.
    #[must_use]
    pub fn start(window: HWND, message: u32) -> Option<Self> {
        let path = database_path()?;
        let snapshot = Arc::new(Mutex::new(Snapshot::default()));
        let shared = Arc::clone(&snapshot);
        let (stop, stopped) = mpsc::channel();
        let (ready, opened) = mpsc::channel();
        let window = window.0 as isize;
        let thread = thread::Builder::new()
            .name("camdok-badges".into())
            .spawn(move || {
                crate::power::set_thread_efficiency(true);
                let Some(database) = Database::open(&path) else {
                    let _ = ready.send(false);
                    return;
                };
                let _ = ready.send(true);
                let mut version = None;
                loop {
                    let now = database.data_version();
                    if now.is_some() && now != version {
                        version = now;
                        if let Some(badges) = database.badges() {
                            let toasts = database.toasts().unwrap_or_default();
                            let read = Snapshot { badges, toasts };
                            let mut current = shared.lock().unwrap_or_else(PoisonError::into_inner);
                            if *current != read {
                                *current = read;
                                drop(current);
                                // SAFETY: Posts a message with no data to the dock's window.
                                unsafe {
                                    let _ = PostMessageW(
                                        Some(HWND(window as *mut _)),
                                        message,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                            }
                        }
                    }
                    match stopped.recv_timeout(CHECK_EVERY) {
                        Err(RecvTimeoutError::Timeout) => {}
                        _ => return,
                    }
                }
            })
            .ok()?;
        if opened.recv().unwrap_or(false) {
            Some(Self {
                snapshot,
                stop: Some(stop),
                thread: Some(thread),
            })
        } else {
            let _ = thread.join();
            crate::log::line("insignias de Windows: no se pudo leer su base de datos");
            None
        }
    }

    /// Each app's badge, by its AppUserModelID.
    #[must_use]
    pub fn badges(&self) -> HashMap<String, Badge> {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .badges
            .clone()
    }

    /// Active toast summary in Windows Notification Center.
    #[must_use]
    pub fn toasts(&self) -> ToastSummary {
        self.snapshot
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .toasts
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        // Ends the wait at once.
        drop(self.stop.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn database_path() -> Option<String> {
    let local = std::env::var("LOCALAPPDATA").ok()?;
    Some(format!(
        r"{local}\Microsoft\Windows\Notifications\wpndatabase.db"
    ))
}

const SQLITE_OK: c_int = 0;
const SQLITE_ROW: c_int = 100;
const SQLITE_OPEN_READONLY: c_int = 0x01;
const SQLITE_OPEN_URI: c_int = 0x40;
const SQLITE_OPEN_NOMUTEX: c_int = 0x8000;

/// What `GetProcAddress` gives, before it is cast to the real signature.
type Symbol = unsafe extern "system" fn() -> isize;
type OpenV2 =
    unsafe extern "system" fn(*const c_char, *mut *mut c_void, c_int, *const c_char) -> c_int;
type PrepareV2 = unsafe extern "system" fn(
    *mut c_void,
    *const c_char,
    c_int,
    *mut *mut c_void,
    *mut *const c_char,
) -> c_int;
type Step = unsafe extern "system" fn(*mut c_void) -> c_int;
type ColumnInt64 = unsafe extern "system" fn(*mut c_void, c_int) -> i64;
type ColumnBlob = unsafe extern "system" fn(*mut c_void, c_int) -> *const c_void;
type ColumnBytes = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;
type Finalize = unsafe extern "system" fn(*mut c_void) -> c_int;
type Close = unsafe extern "system" fn(*mut c_void) -> c_int;
type BusyTimeout = unsafe extern "system" fn(*mut c_void, c_int) -> c_int;

/// The few calls of Windows' SQLite this needs.
struct Sqlite {
    open_v2: OpenV2,
    prepare_v2: PrepareV2,
    step: Step,
    column_int64: ColumnInt64,
    column_blob: ColumnBlob,
    column_bytes: ColumnBytes,
    finalize: Finalize,
    close: Close,
    busy_timeout: BusyTimeout,
}

impl Sqlite {
    fn load() -> Option<Self> {
        // SAFETY: Loads a library from System32 only; each symbol is cast to
        // the signature SQLite documents for it.
        unsafe {
            let library: HMODULE =
                LoadLibraryExW(w!("winsqlite3.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
            let symbol = |name: &[u8]| GetProcAddress(library, PCSTR(name.as_ptr()));
            Some(Self {
                open_v2: std::mem::transmute::<Symbol, OpenV2>(symbol(b"sqlite3_open_v2\0")?),
                prepare_v2: std::mem::transmute::<Symbol, PrepareV2>(symbol(
                    b"sqlite3_prepare_v2\0",
                )?),
                step: std::mem::transmute::<Symbol, Step>(symbol(b"sqlite3_step\0")?),
                column_int64: std::mem::transmute::<Symbol, ColumnInt64>(symbol(
                    b"sqlite3_column_int64\0",
                )?),
                column_blob: std::mem::transmute::<Symbol, ColumnBlob>(symbol(
                    b"sqlite3_column_blob\0",
                )?),
                column_bytes: std::mem::transmute::<Symbol, ColumnBytes>(symbol(
                    b"sqlite3_column_bytes\0",
                )?),
                finalize: std::mem::transmute::<Symbol, Finalize>(symbol(b"sqlite3_finalize\0")?),
                close: std::mem::transmute::<Symbol, Close>(symbol(b"sqlite3_close\0")?),
                busy_timeout: std::mem::transmute::<Symbol, BusyTimeout>(symbol(
                    b"sqlite3_busy_timeout\0",
                )?),
            })
        }
    }
}

/// A read-only connection to the notification database.
struct Database {
    sqlite: Sqlite,
    connection: *mut c_void,
}

impl Database {
    fn open(path: &str) -> Option<Self> {
        let sqlite = Sqlite::load()?;
        let uri = CString::new(format!("file:{}?mode=ro", path.replace('\\', "/"))).ok()?;
        let mut connection = std::ptr::null_mut();
        // SAFETY: The URI is a valid C string; the connection is closed in Drop.
        let result = unsafe {
            (sqlite.open_v2)(
                uri.as_ptr(),
                &mut connection,
                SQLITE_OPEN_READONLY | SQLITE_OPEN_URI | SQLITE_OPEN_NOMUTEX,
                std::ptr::null(),
            )
        };
        let database = Self { sqlite, connection };
        if result != SQLITE_OK || connection.is_null() {
            return None;
        }
        // SAFETY: A live connection. The service may hold a write briefly.
        unsafe { (database.sqlite.busy_timeout)(database.connection, 200) };
        // Only a database with the expected tables is read at all.
        database.badges()?;
        Some(database)
    }

    /// Runs `sql`, calling `row` for each result row.
    fn query(&self, sql: &str, mut row: impl FnMut(&Self, *mut c_void)) -> Option<()> {
        let sql = CString::new(sql).ok()?;
        let mut statement = std::ptr::null_mut();
        // SAFETY: A live connection and a valid statement, finalized below.
        unsafe {
            if (self.sqlite.prepare_v2)(
                self.connection,
                sql.as_ptr(),
                -1,
                &mut statement,
                std::ptr::null_mut(),
            ) != SQLITE_OK
            {
                return None;
            }
            while (self.sqlite.step)(statement) == SQLITE_ROW {
                row(self, statement);
            }
            (self.sqlite.finalize)(statement);
        }
        Some(())
    }

    /// Text or blob column `index` of the current row, as a string.
    fn text(&self, statement: *mut c_void, index: c_int) -> String {
        // SAFETY: The pointer and length come from SQLite for the current
        // row and are read before the next step.
        unsafe {
            let data = (self.sqlite.column_blob)(statement, index);
            let len = (self.sqlite.column_bytes)(statement, index);
            if data.is_null() || len <= 0 {
                return String::new();
            }
            String::from_utf8_lossy(std::slice::from_raw_parts(data.cast::<u8>(), len as usize))
                .into_owned()
        }
    }

    /// Changes whenever another process writes to the database.
    fn data_version(&self) -> Option<i64> {
        let mut version = None;
        self.query("PRAGMA data_version", |database, statement| {
            // SAFETY: Column 0 of the current row.
            version = Some(unsafe { (database.sqlite.column_int64)(statement, 0) });
        })?;
        version
    }

    /// Each app's current badge, by its AppUserModelID.
    fn badges(&self) -> Option<HashMap<String, Badge>> {
        let mut badges = HashMap::new();
        self.query(
            "SELECT h.PrimaryId, n.Payload FROM Notification n \
             JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
             WHERE n.Type = 'badge'",
            |database, statement| {
                let app = database.text(statement, 0);
                if let Some(badge) = parse(&database.text(statement, 1))
                    && !app.is_empty()
                {
                    badges.insert(app, badge);
                }
            },
        )?;
        Some(badges)
    }

    fn recent(&self, limit: usize) -> Option<Vec<Toast>> {
        const TICKS_PER_MINUTE: i64 = 600_000_000;
        let (now, cleared) = (now_filetime(), cleared());
        let sql = format!(
            "SELECT h.PrimaryId, n.Payload, n.ArrivalTime FROM Notification n \
             JOIN NotificationHandler h ON h.RecordId = n.HandlerId \
             WHERE n.Type = 'toast' AND (n.ExpiryTime = 0 OR n.ExpiryTime > {now}) \
             AND n.ArrivalTime > {cleared} \
             ORDER BY n.ArrivalTime DESC LIMIT {limit}"
        );
        let mut toasts = Vec::new();
        self.query(&sql, |database, statement| {
            let app = database.text(statement, 0);
            let mut lines = toast_lines(&database.text(statement, 1)).into_iter();
            let Some(title) = lines.next() else { return };
            // SAFETY: Column 2 of the current row.
            let arrived = unsafe { (database.sqlite.column_int64)(statement, 2) };
            let minutes = now.saturating_sub(arrived).max(0) / TICKS_PER_MINUTE;
            toasts.push(Toast {
                name: crate::names::display_name(&format!("shell:AppsFolder\\{app}")),
                app,
                title,
                body: lines.collect::<Vec<_>>().join(" "),
                minutes: u32::try_from(minutes).unwrap_or(u32::MAX),
            });
        })?;
        Some(toasts)
    }

    /// Active (non-expired) toast notifications currently in Notification Center.
    fn toasts(&self) -> Option<ToastSummary> {
        let (now, cleared) = (now_filetime(), cleared());
        let sql = format!(
            "SELECT COUNT(*), COALESCE(MAX(Id), 0) FROM Notification \
             WHERE Type = 'toast' AND (ExpiryTime = 0 OR ExpiryTime > {now}) \
             AND ArrivalTime > {cleared}"
        );
        let mut summary = ToastSummary::default();
        self.query(&sql, |database, statement| {
            // SAFETY: Columns 0 and 1 of the current aggregate row.
            let count = unsafe { (database.sqlite.column_int64)(statement, 0) };
            let latest = unsafe { (database.sqlite.column_int64)(statement, 1) };
            summary = ToastSummary {
                count: u32::try_from(count.max(0)).unwrap_or(u32::MAX),
                latest_id: latest.max(0),
            };
        })?;
        Some(summary)
    }
}

/// Until when notifications were cleared, as a FILETIME; -1 is not read yet.
static CLEARED: AtomicI64 = AtomicI64::new(-1);

fn cleared_file() -> Option<std::path::PathBuf> {
    let root = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::Path::new(&root).join("Camdok").join("notifications-cleared"))
}

fn cleared() -> i64 {
    let known = CLEARED.load(Ordering::Relaxed);
    if known >= 0 {
        return known;
    }
    let read = cleared_file()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| text.trim().parse().ok())
        // One from the future, after the clock was put back, would hide all.
        .filter(|at| (0..=now_filetime()).contains(at))
        .unwrap_or(0);
    CLEARED.store(read, Ordering::Relaxed);
    read
}

/// Clears the list, and Windows' own as far as the apps in it allow.
pub fn clear() {
    let apps: HashSet<String> = recent(200).into_iter().map(|toast| toast.app).collect();
    let now = now_filetime();
    CLEARED.store(now, Ordering::Relaxed);
    if let Some(path) = cleared_file() {
        let _ = std::fs::write(path, now.to_string());
    }
    let _ = std::thread::Builder::new()
        .name("clear notifications".into())
        .spawn(move || {
            let Ok(history) = ToastNotificationManager::History() else { return };
            for app in apps {
                if let Err(error) = history.ClearWithId(&HSTRING::from(app.as_str())) {
                    crate::log::line(&format!("bildirim temizleme: {app}: {error}"));
                }
            }
        });
}

/// Current UTC time as a Windows FILETIME (100-ns ticks since 1601-01-01).
fn now_filetime() -> i64 {
    const WINDOWS_EPOCH_OFFSET_SECS: u64 = 11_644_473_600;
    const TICKS_PER_SEC: u64 = 10_000_000;
    let Ok(since_unix) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return 0;
    };
    let secs = since_unix
        .as_secs()
        .saturating_add(WINDOWS_EPOCH_OFFSET_SECS);
    let subsec_ticks = u64::from(since_unix.subsec_nanos() / 100);
    i64::try_from(
        secs.saturating_mul(TICKS_PER_SEC)
            .saturating_add(subsec_ticks),
    )
    .unwrap_or(i64::MAX)
}

impl Drop for Database {
    fn drop(&mut self) {
        // SAFETY: Our own connection, closed once.
        unsafe { (self.sqlite.close)(self.connection) };
    }
}

// SAFETY: The connection is used only by the thread that owns the Database.
unsafe impl Send for Database {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badge_payloads_become_counts_dots_or_nothing() {
        assert_eq!(parse(r#"<badge value="7"/>"#), Some(Badge::Count(7)));
        assert_eq!(
            parse(r#"<badge version="1" value='12'/>"#),
            Some(Badge::Count(12))
        );
        assert_eq!(parse(r#"<badge value="newMessage"/>"#), Some(Badge::Dot));
        assert_eq!(parse(r#"<badge value="alert"/>"#), Some(Badge::Dot));
        assert_eq!(parse(r#"<badge value="0"/>"#), None);
        assert_eq!(parse(r#"<badge value="none"/>"#), None);
        assert_eq!(parse("<badge/>"), None);
        assert_eq!(parse(""), None);
        assert_eq!(Badge::Count(4000).text(), "99+");
        assert_eq!(Badge::Count(7).text(), "7");
        assert_eq!(Badge::Dot.text(), "");
    }

    #[test]
    fn toast_text_is_read_without_markup_or_small_print() {
        let toast = r#"<toast launch="a"><visual><binding template="ToastGeneric">
            <image src="x"/><text hint-maxLines="1">Tom &amp; Ada &#x1F44B;</text>
            <text>first
            second</text><text/><text placement="attribution">via app</text>
            </binding></visual><actions><action content="Reply"/></actions></toast>"#;
        assert_eq!(toast_lines(toast), ["Tom & Ada 👋", "first second"]);
        assert!(toast_lines("<toast/>").is_empty());
        assert_eq!(unescape("a & b &nope; c"), "a & b &nope; c");
        assert_eq!(unescape("<![CDATA[1 < 2]]>"), "1 < 2");
    }

    #[test]
    fn unread_toasts_track_active_and_seen_ids() {
        let none = ToastSummary::default();
        assert!(!has_unread_toasts(none, 0));

        let first = ToastSummary {
            count: 1,
            latest_id: 42,
        };
        assert!(has_unread_toasts(first, 0));
        assert!(!has_unread_toasts(first, 42));

        // A new Chrome/PWA toast increments latest_id and lights the dot again.
        let newer = ToastSummary {
            count: 2,
            latest_id: 43,
        };
        assert!(has_unread_toasts(newer, 42));

        // Clearing all notifications turns the dot off regardless of seen_id.
        assert!(!has_unread_toasts(
            ToastSummary {
                count: 0,
                latest_id: 43,
            },
            0
        ));
    }

    /// Reads this machine's notification database, read-only. Prints only
    /// how many badges there are, never which apps or what they say.
    #[test]
    #[ignore = "reads the local Windows notification database"]
    fn the_notification_database_reads_here() -> Result<(), &'static str> {
        let path = database_path().ok_or("LOCALAPPDATA")?;
        let database = Database::open(&path).ok_or("unreadable database")?;
        assert!(database.data_version().is_some());
        println!(
            "badges: {}",
            database.badges().map_or(0, |badges| badges.len())
        );
        Ok(())
    }
}
