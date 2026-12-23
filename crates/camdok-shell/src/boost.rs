//! The volume of single apps, and making them, or everything, louder than
//! Windows can.
//!
//! An app's volume ends at 100%. So the app is turned down to where it cannot
//! be heard, its sound is taken from Windows as numbers, made louder and played
//! by us. A limiter that sees each peak coming turns it down smoothly, so loud
//! passages do not crackle. For everything at once the speakers are turned up
//! first, which costs no quality at all, and only the rest is made this way.
//!
//! Windows remembers the volume of an app for good. What it was is written down
//! before it is touched, and put back by [`restore`] if we could not.

use std::{
    collections::{HashMap, VecDeque},
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc::{Sender, channel},
    },
    thread::JoinHandle,
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, E_FAIL, FILETIME, HANDLE},
        Media::Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, ActivateAudioInterfaceAsync,
            AudioSessionStateActive, AudioSessionStateExpired,
            Endpoints::{IAudioEndpointVolume, IAudioMeterInformation}, IActivateAudioInterfaceAsyncOperation,
            IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            IAudioRenderClient, IAudioSessionControl, IAudioSessionControl2,
            IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume,
            MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
                CoTaskMemFree, CoUninitialize,
            },
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            Threading::{
                CreateEventW, GetCurrentProcessId, GetProcessTimes, OpenProcess,
                PROCESS_QUERY_LIMITED_INFORMATION, WaitForMultipleObjects,
            },
        },
    },
    core::{Error, IUnknown, Interface, PWSTR, Ref, Result, implement, w},
};

const RATE: u32 = 48_000;
/// What is left of the app itself: 40 dB down, under its own louder copy.
const HUSH: f32 = 0.01;
/// The loudest we ever play, a little under what makes speakers clip.
const CEILING: f32 = 0.89;
/// How far ahead the limiter sees, in frames: 5 ms.
const AHEAD: usize = 240;
/// How long it stays down after a peak: 25 ms, more than half a wave of the
/// deepest bass. Coming up between two swings of one wave is what distorts.
const HOLD: usize = 1200;
/// 10 ms of sound, what Windows hands over at a time.
const PACKET: usize = 480;
/// What is kept in front of the speakers.
const CUSHION: usize = 2 * PACKET;

/// What is made louder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// One app, by the name of its program, as "Spotify".
    App(String),
    /// Every app that plays.
    All,
}

/// Something being made louder. Dropped, it sounds as before.
pub struct Booster {
    source: Source,
    /// In percent; 0 asks the thread to stop.
    level: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Booster {
    #[must_use]
    pub fn start(source: Source, percent: u32) -> Self {
        let level = Arc::new(AtomicU32::new(percent));
        let (what, wanted) = (source.clone(), level.clone());
        let thread = std::thread::Builder::new()
            .name("boost".into())
            .spawn(move || run(&what, &wanted))
            .ok();
        Self {
            source,
            level,
            thread,
        }
    }

    #[must_use]
    pub fn source(&self) -> &Source {
        &self.source
    }

    #[must_use]
    pub fn percent(&self) -> u32 {
        self.level.load(Ordering::Relaxed)
    }

    pub fn set_percent(&self, percent: u32) {
        self.level.store(percent.max(1), Ordering::Relaxed);
    }
}

impl Drop for Booster {
    fn drop(&mut self) {
        self.level.store(0, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            // It fades out for a few hundredths of a second and puts the
            // volume back, which has to be done before the dock may end.
            let _ = thread.join();
        }
    }
}

fn run(source: &Source, level: &AtomicU32) {
    // SAFETY: This thread's own COM apartment, left once everything is dropped.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
    }
    let mut told = false;
    let mut lift = None;
    while level.load(Ordering::Relaxed) != 0 {
        let asked = level.load(Ordering::Relaxed);
        // Ends as well when the app closes or the sound moves to other speakers.
        if let Err(error) = boost(source, level, &mut lift)
            && !std::mem::replace(&mut told, true)
        {
            crate::log::line(&format!("ses yükseltme: {error}"));
        }
        for _ in 0..10 {
            if level.load(Ordering::Relaxed) != asked {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    drop(lift);
    restore_sessions();
    // SAFETY: Balances the call above.
    unsafe { CoUninitialize() };
}

/// The speakers turned up on behalf of everything, as far as they go.
struct Lift {
    volume: IAudioEndpointVolume,
    device: String,
    /// In decibels: before, as we left them, and the most they do.
    before: f32,
    now: f32,
    most: f32,
}

/// Where the level of raised speakers is written down, for after a crash:
/// before, as we left them, and which.
fn lift_note() -> Option<PathBuf> {
    note().map(|path| path.with_file_name("boost-speakers"))
}

fn parse_lift(text: &str) -> Option<(f32, f32, &str)> {
    let mut parts = text.trim_end().splitn(3, '\t');
    let before: f32 = parts.next()?.parse().ok()?;
    let now: f32 = parts.next()?.parse().ok()?;
    (before.is_finite() && before <= now).then_some((before, now, parts.next()?))
}

/// Turns speakers down that a run of ours which crashed left turned up.
fn restore_speakers() {
    let Some(path) = lift_note() else { return };
    let Ok(text) = fs::read_to_string(&path) else { return };
    if let Some((before, now, id)) = parse_lift(&text) {
        let Ok((device, _)) = speakers().and_then(|found| {
            // Others now: these keep their note until they are back.
            if found.1 == id { Ok(found) } else { Err(failed("other speakers")) }
        }) else {
            return;
        };
        if let Ok(mut lift) = Lift::of(&device, id) {
            (lift.before, lift.now) = (before, now);
            drop(lift);
        }
    }
    let _ = fs::remove_file(path);
}

impl Lift {
    fn of(device: &IMMDevice, id: &str) -> Result<Self> {
        // SAFETY: COM calls on live objects and values of ours.
        unsafe {
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            let before = volume.GetMasterVolumeLevel()?;
            let (mut least, mut most, mut step) = (0.0, 0.0, 0.0);
            volume.GetVolumeRange(&mut least, &mut most, &mut step)?;
            Ok(Self {
                volume,
                device: id.to_owned(),
                before,
                now: before,
                most,
            })
        }
    }

    /// Whether the volume was changed by someone else since.
    fn moved(&self) -> bool {
        // SAFETY: A plain query of a live COM object.
        unsafe { self.volume.GetMasterVolumeLevel() }
            .is_ok_and(|level| (level - self.now).abs() > 0.4)
    }

    /// Turns up to `percent` of before; returns what is left to do, as a gain.
    fn to(&mut self, percent: u32) -> Result<f32> {
        if self.moved() {
            // SAFETY: As above.
            self.before = unsafe { self.volume.GetMasterVolumeLevel()? };
        }
        let (level, rest) = lifted(self.before, self.most, percent);
        self.write(level)?;
        // SAFETY: As above.
        unsafe {
            self.volume.SetMasterVolumeLevel(level, std::ptr::null())?;
            // Speakers have steps: this is where they really are.
            self.now = self.volume.GetMasterVolumeLevel()?;
        }
        self.write(self.now)?;
        Ok(rest)
    }

    /// Louder than asked for is not to outlast us, so without a note we do not.
    fn write(&self, now: f32) -> Result<()> {
        let text = format!("{}\t{now}\t{}", self.before, self.device);
        lift_note()
            .and_then(|path| fs::write(path, text).ok())
            .ok_or_else(|| failed("the level of the speakers could not be written down"))
    }
}

impl Drop for Lift {
    fn drop(&mut self) {
        // Moved by the user, it is where they want it.
        if !self.moved() {
            // SAFETY: As above.
            unsafe {
                let _ = self.volume.SetMasterVolumeLevel(self.before, std::ptr::null());
            }
        }
        if let Some(path) = lift_note() {
            let _ = fs::remove_file(path);
        }
    }
}

/// The level for speakers at `before` that go up to `most`, both in decibels,
/// to be `percent` as loud, and the gain still missing then.
fn lifted(before: f32, most: f32, percent: u32) -> (f32, f32) {
    let wanted = before + 20.0 * (percent.max(1) as f32 / 100.0).log10();
    let level = wanted.min(most.max(before));
    (level, 10f32.powf((wanted - level) / 20.0))
}

fn failed(what: &str) -> Error {
    Error::new(E_FAIL, what)
}

/* --------------------------------------------------------------- Sessions */

/// One app's entry in the volume mixer.
#[derive(Clone)]
struct Session {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    pid: u32,
    /// Of the app, the same after a restart, and of this very entry.
    id: String,
    entry: String,
}

impl Session {
    fn active(&self) -> bool {
        // SAFETY: A plain query of a live COM object.
        unsafe { self.control.GetState() }.is_ok_and(|state| state == AudioSessionStateActive)
    }

    fn peak(&self) -> f32 {
        self.control
            .cast::<IAudioMeterInformation>()
            // SAFETY: As above.
            .and_then(|meter| unsafe { meter.GetPeakValue() })
            .unwrap_or_default()
    }
}

/// Text Windows allocated for us.
fn owned(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: A terminated string from CoTaskMemAlloc, freed once.
    unsafe {
        let copy = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0.cast()));
        copy
    }
}

fn speakers() -> Result<(IMMDevice, String)> {
    // SAFETY: COM is initialized on the calling thread.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = owned(device.GetId()?);
        Ok((device, id))
    }
}

/// Every app in the mixer of `device`, without us and Windows' own sounds.
fn sessions(device: &IMMDevice) -> Result<Vec<Session>> {
    // SAFETY: COM calls on live objects.
    unsafe {
        let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
        let list = manager.GetSessionEnumerator()?;
        let own = GetCurrentProcessId();
        Ok((0..list.GetCount()?)
            .filter_map(|index| {
                let control: IAudioSessionControl2 = list.GetSession(index).ok()?.cast().ok()?;
                let pid = control.GetProcessId().ok()?;
                (pid != 0 && pid != own).then_some(())?;
                Some(Session {
                    volume: control.cast().ok()?,
                    id: owned(control.GetSessionIdentifier().ok()?),
                    entry: owned(control.GetSessionInstanceIdentifier().ok()?),
                    control,
                    pid,
                })
            })
            .collect())
    }
}

/// Whether the program at `image` is the one a player calls itself.
fn is_source(image: &str, source: &str) -> bool {
    let name = image.rsplit(['\\', '/']).next().unwrap_or(image);
    let stem = name.rsplit_once('.').map_or(name, |(stem, _)| stem);
    let plain = |text: &str| -> String {
        text.chars()
            .filter(|letter| letter.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect()
    };
    let (stem, source) = (plain(stem), plain(source));
    // "msedge" for "Microsoft Edge", "chrome" for "Google Chrome".
    let short = stem.strip_prefix("ms").unwrap_or(&stem);
    !source.is_empty() && (source.contains(short) || stem.contains(&source))
}

/// The entries of `source`: of its process that plays, if it has several.
fn find(device: &IMMDevice, source: &str) -> Result<Vec<Session>> {
    let mut all = sessions(device)?;
    let loudest = all
        .iter()
        .filter(|session| {
            crate::tracker::process_image(session.pid)
                .is_some_and(|image| is_source(&image, source))
        })
        .max_by(|a, b| {
            (a.active(), a.peak())
                .partial_cmp(&(b.active(), b.peak()))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|session| session.pid)
        .ok_or_else(|| failed("çalan uygulama ses karıştırıcısında yok"))?;
    all.retain(|session| session.pid == loudest);
    Ok(all)
}

/// One app's own volume, the one in Windows' mixer.
pub struct AppVolume {
    source: String,
    sessions: Vec<Session>,
}

impl AppVolume {
    /// Needs COM on the calling thread. `None` while the app has no sound.
    #[must_use]
    pub fn of(source: &str) -> Option<Self> {
        let (device, _) = speakers().ok()?;
        Some(Self {
            source: source.to_owned(),
            sessions: find(&device, source).ok()?,
        })
    }

    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// In percent, and whether it is muted. `None` once the app has closed.
    #[must_use]
    pub fn get(&self) -> Option<(u8, bool)> {
        let session = self.sessions.first()?;
        // SAFETY: Plain queries of live COM objects.
        let (state, set, muted) = unsafe {
            (
                session.control.GetState().ok()?,
                session.volume.GetMasterVolume().ok()?,
                session.volume.GetMute().ok()?.as_bool(),
            )
        };
        if state == AudioSessionStateExpired {
            return None;
        }
        let volume = held(&session.id).unwrap_or(set);
        Some(((volume.clamp(0.0, 1.0) * 100.0).round() as u8, muted))
    }

    pub fn set_percent(&self, percent: u8) {
        let volume = f32::from(percent.min(100)) / 100.0;
        for session in &self.sessions {
            // While we hold it down, the one that does turns it up.
            if !set_held(&session.id, volume) {
                // SAFETY: A plain call on a live COM object.
                unsafe {
                    let _ = session.volume.SetMasterVolume(volume, std::ptr::null());
                }
            }
        }
        if percent > 0 {
            self.set_muted(false);
        }
    }

    pub fn set_muted(&self, muted: bool) {
        for session in &self.sessions {
            // SAFETY: A plain call on a live COM object.
            unsafe {
                let _ = session.volume.SetMute(muted, std::ptr::null());
            }
        }
    }
}

/// When the process began, to know a parent from a later process that got the
/// number of one.
fn began(pid: u32) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    let [start, end, kernel, user] = &mut times;
    // SAFETY: The handle is closed here; the times are ours.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let read = GetProcessTimes(process, start, end, kernel, user);
        let _ = CloseHandle(process);
        read.ok()?;
    }
    Some(u64::from(start.dwHighDateTime) << 32 | u64::from(start.dwLowDateTime))
}

/// Who started whom.
fn parents() -> HashMap<u32, u32> {
    let mut all = HashMap::new();
    // SAFETY: The snapshot is closed here; `entry` has its size set.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            all.insert(entry.th32ProcessID, entry.th32ParentProcessID);
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    all
}

/// Whether `pid` was started by `above`, or by something that was.
fn is_under(pid: u32, above: u32, parents: &HashMap<u32, u32>) -> bool {
    let mut at = pid;
    for _ in 0..32 {
        let Some(&parent) = parents.get(&at) else { return false };
        if parent == 0 || parent == at || began(parent) > began(at) {
            return false;
        }
        if parent == above {
            return true;
        }
        at = parent;
    }
    false
}

/* ------------------------------------------------------- The volume before */

fn note() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|root| Path::new(&root).join("Camdok").join("boost-restore"))
}

fn parse_note(text: &str) -> Vec<(f32, String)> {
    text.lines()
        .filter_map(|line| {
            let (volume, id) = line.split_once('\t')?;
            let volume: f32 = volume.parse().ok()?;
            (0.0..=1.0).contains(&volume).then(|| (volume, id.to_owned()))
        })
        .collect()
}

fn read_note() -> Vec<(f32, String)> {
    note()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|text| parse_note(&text))
        .unwrap_or_default()
}

fn write_note(notes: &[(f32, String)]) -> std::io::Result<()> {
    let path = note().ok_or(std::io::ErrorKind::NotFound)?;
    if notes.is_empty() {
        return fs::remove_file(path);
    }
    let text: String = notes
        .iter()
        .map(|(volume, id)| format!("{volume}\t{id}\n"))
        .collect();
    fs::write(path, text)
}

/// The apps we hold down: which, what their volume is meant to be, and how many
/// entries of the mixer share it. The note says the same, for after a crash.
static HELD: Mutex<Vec<(String, f32, u32)>> = Mutex::new(Vec::new());

fn held(id: &str) -> Option<f32> {
    let all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    all.iter().find(|(other, ..)| other == id).map(|(_, volume, _)| *volume)
}

/// Returns whether we hold `id` down at all.
fn set_held(id: &str, volume: f32) -> bool {
    let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(entry) = all.iter_mut().find(|(other, ..)| other == id) else {
        return false;
    };
    if entry.1 != volume {
        entry.1 = volume;
        let mut notes = read_note();
        notes.retain(|(_, other)| other != id);
        notes.push((volume, id.to_owned()));
        let _ = write_note(&notes);
    }
    true
}

/// The volume `session` really has, which is the one noted if we turned it down
/// before, and a note of it. Nothing is touched unless that could be written.
fn remember(session: &Session) -> Result<f32> {
    let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some((_, volume, users)) = all.iter_mut().find(|(id, ..)| *id == session.id) {
        *users += 1;
        return Ok(*volume);
    }
    let mut notes = read_note();
    let volume = match notes.iter().find(|(_, id)| *id == session.id) {
        Some((volume, _)) => *volume,
        None => {
            // SAFETY: A plain query of a live COM object.
            let volume = unsafe { session.volume.GetMasterVolume()? };
            notes.push((volume, session.id.clone()));
            write_note(&notes).map_err(|error| failed(&error.to_string()))?;
            volume
        }
    };
    all.push((session.id.clone(), volume, 1));
    Ok(volume)
}

/// `done` is whether the app has its volume back, so that no note is needed.
fn forget(id: &str, done: bool) {
    let mut all = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(at) = all.iter().position(|(other, ..)| other == id) else { return };
    all[at].2 -= 1;
    if all[at].2 > 0 {
        return;
    }
    all.remove(at);
    if done {
        let mut notes = read_note();
        notes.retain(|(_, other)| other != id);
        let _ = write_note(&notes);
    }
}

fn restore_sessions() {
    let mut notes = read_note();
    if notes.is_empty() {
        return;
    }
    let Ok(all) = speakers().and_then(|(device, _)| sessions(&device)) else {
        return;
    };
    // An app that is closed now keeps its note until it is back.
    notes.retain(|(volume, id)| {
        if held(id).is_some() {
            return true;
        }
        let mut found = false;
        for session in all.iter().filter(|session| session.id == *id) {
            // SAFETY: A plain call on a live COM object.
            found |= unsafe { session.volume.SetMasterVolume(*volume, std::ptr::null()) }.is_ok();
        }
        !found
    });
    let _ = write_note(&notes);
}

/// Puts back the volume of apps a Camdok that crashed had turned down. Without a
/// note, which is nearly always, this only looks for one file.
pub fn restore() {
    if [note(), lift_note()].iter().flatten().all(|path| !path.exists()) {
        return;
    }
    let _ = std::thread::spawn(|| {
        // SAFETY: This thread's own COM apartment.
        unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
                // Before the apps are heard at their own volume again.
                restore_speakers();
                restore_sessions();
                CoUninitialize();
            }
        }
    })
    .join();
}

/* ----------------------------------------------------------------- Streams */

fn format() -> WAVEFORMATEX {
    WAVEFORMATEX {
        // WAVE_FORMAT_IEEE_FLOAT
        wFormatTag: 3,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

/// A VT_BLOB, laid out as Windows' PROPVARIANT. That type would free the data,
/// which is on our stack.
#[repr(C)]
struct Blob {
    kind: u16,
    reserved: [u16; 3],
    size: u32,
    data: *const c_void,
    rest: usize,
}

/// AUDIOCLIENT_ACTIVATION_PARAMS for the sound of one process and its children.
#[repr(C)]
struct OneProcess {
    kind: u32,
    pid: u32,
    mode: u32,
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<'_, IActivateAudioInterfaceAsyncOperation>) -> Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        // SAFETY: Ours, closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct Capture {
    client: IAudioClient,
    packets: IAudioCaptureClient,
    event: Event,
}

impl Capture {
    fn of(pid: u32) -> Result<Self> {
        let wanted = OneProcess {
            kind: 1,
            pid,
            mode: 0,
        };
        let blob = Blob {
            kind: 65,
            reserved: [0; 3],
            size: size_of::<OneProcess>() as u32,
            data: (&raw const wanted).cast(),
            rest: 0,
        };
        let (sender, ready) = channel();
        let handler: IActivateAudioInterfaceCompletionHandler = Ready(sender).into();
        // SAFETY: `blob` and `wanted` have the layout Windows expects and
        // outlive the activation, which is waited for here.
        unsafe {
            let started = ActivateAudioInterfaceAsync(
                w!("VAD\\Process_Loopback"),
                &IAudioClient::IID,
                Some((&raw const blob).cast()),
                &handler,
            )?;
            // Never left early: Windows may still read what is on this stack.
            let _ = ready.recv();
            let mut result = windows::core::HRESULT(0);
            let mut client: Option<IUnknown> = None;
            started.GetActivateResult(&mut result, &mut client)?;
            result.ok()?;
            let client: IAudioClient = client.ok_or_else(|| failed("ses alınamadı"))?.cast()?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                200_000,
                0,
                &format(),
                None,
            )?;
            let event = Event(CreateEventW(None, false, false, None)?);
            client.SetEventHandle(event.0)?;
            Ok(Self {
                packets: client.GetService()?,
                client,
                event,
            })
        }
    }

    /// Adds what has come so far to `into`.
    fn take(&self, into: &mut Vec<[f32; 2]>) -> Result<()> {
        // SAFETY: Each buffer is read within the frames Windows reports for it
        // and released before the next one.
        unsafe {
            while self.packets.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                self.packets
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                // AUDCLNT_BUFFERFLAGS_SILENT
                if flags & 2 != 0 || data.is_null() {
                    into.resize(into.len() + frames as usize, [0.0; 2]);
                } else {
                    into.extend_from_slice(std::slice::from_raw_parts(
                        data.cast::<[f32; 2]>(),
                        frames as usize,
                    ));
                }
                self.packets.ReleaseBuffer(frames)?;
            }
        }
        Ok(())
    }
}

struct Output {
    client: IAudioClient,
    render: IAudioRenderClient,
    room: u32,
}

impl Output {
    fn on(device: &IMMDevice) -> Result<Self> {
        // SAFETY: COM calls on live objects.
        unsafe {
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                400_000,
                0,
                &format(),
                None,
            )?;
            // During a call Windows turns other apps down. The sound we take is
            // turned down already, so ours must not be once more.
            if let Ok(session) = client.GetService::<IAudioSessionControl>()
                && let Ok(session) = session.cast::<IAudioSessionControl2>()
            {
                let _ = session.SetDuckingPreference(true);
            }
            Ok(Self {
                render: client.GetService()?,
                room: client.GetBufferSize()?,
                client,
            })
        }
    }

    /// How many frames fit, and how many wait to be played.
    fn room(&self) -> Result<(usize, usize)> {
        // SAFETY: A plain query of a live COM object.
        let ahead = unsafe { self.client.GetCurrentPadding()? }.min(self.room);
        Ok(((self.room - ahead) as usize, ahead as usize))
    }

    /// `sound` must fit.
    fn play(&mut self, sound: &[[f32; 2]]) -> Result<()> {
        // SAFETY: Only the frames asked for are written, then handed over.
        unsafe {
            let buffer = self.render.GetBuffer(sound.len() as u32)?.cast::<[f32; 2]>();
            for (at, frame) in sound.iter().enumerate() {
                buffer.add(at).write_unaligned(*frame);
            }
            self.render.ReleaseBuffer(sound.len() as u32, 0)
        }
    }
}

/// Turns one entry of the mixer down for as long as it lives.
struct Hushed {
    session: Session,
    /// The volume its app is meant to have, and what we left it at.
    before: f32,
    left_at: f32,
}

impl Hushed {
    fn new(session: Session) -> Result<Self> {
        let mut hushed = Self {
            before: remember(&session)?,
            session,
            left_at: 0.0,
        };
        hushed.again()?;
        Ok(hushed)
    }

    fn again(&mut self) -> Result<()> {
        self.left_at = self.before * HUSH;
        // SAFETY: A plain call on a live COM object.
        unsafe {
            self.session
                .volume
                .SetMasterVolume(self.left_at, std::ptr::null())
        }
    }

    /// Follows a new volume: from our own slider, or set by the app itself or
    /// in the mixer, which is taken as what the app is meant to have.
    fn follow(&mut self) -> Result<()> {
        // SAFETY: A plain query of a live COM object.
        let now = unsafe { self.session.volume.GetMasterVolume()? };
        if (now - self.left_at).abs() > 0.0005 + self.left_at * 0.05 {
            set_held(&self.session.id, now);
        }
        let wanted = held(&self.session.id).unwrap_or(self.before);
        if wanted != self.before || now != self.left_at {
            self.before = wanted;
            self.again()?;
        }
        Ok(())
    }
}

impl Drop for Hushed {
    fn drop(&mut self) {
        let before = held(&self.session.id).unwrap_or(self.before);
        // SAFETY: Plain calls on live COM objects.
        let (back, state) = unsafe {
            (
                self.session
                    .volume
                    .SetMasterVolume(before, std::ptr::null()),
                self.session.control.GetState(),
            )
        };
        // Of an app that has closed, Windows keeps the old one: the note stays.
        let closed = state.is_ok_and(|state| state == AudioSessionStateExpired);
        forget(&self.session.id, back.is_ok() && !closed);
    }
}

/// Sound on its way from one app into the mix.
#[derive(Default)]
struct Queue {
    waiting: VecDeque<[f32; 2]>,
    /// When the last of it came.
    last: Option<Instant>,
}

/// Adds up what the apps have, at most `room` frames. An app whose next packet
/// is only late is waited for, or it would have a gap; the speakers have enough
/// to play meanwhile.
fn mix_into<'a>(
    mix: &mut Vec<[f32; 2]>,
    queues: impl Iterator<Item = &'a mut Queue>,
    room: usize,
    now: Instant,
) {
    const LATE: Duration = Duration::from_millis(25);
    let mut queues: Vec<_> = queues.collect();
    let playing = |queue: &Queue| {
        queue
            .last
            .is_some_and(|last| now.saturating_duration_since(last) < LATE)
    };
    let lengths = |only_playing: bool| {
        queues
            .iter()
            .filter(move |queue| !only_playing || playing(queue))
            .map(|queue| queue.waiting.len())
    };
    let frames = lengths(true)
        .min()
        .or_else(|| lengths(false).max())
        .unwrap_or(0)
        .min(room);
    mix.resize(frames, [0.0; 2]);
    for queue in &mut queues {
        let part = frames.min(queue.waiting.len());
        for (sum, frame) in mix.iter_mut().zip(queue.waiting.drain(..part)) {
            sum[0] += frame[0];
            sum[1] += frame[1];
        }
        // Behind by more than this, the picture of a video would run ahead.
        let late = queue.waiting.len().saturating_sub(4 * PACKET);
        queue.waiting.drain(..late);
    }
}

/// One app held down and listened to.
struct Voice {
    pid: u32,
    hushed: Vec<Hushed>,
    capture: Capture,
    guard: Guard,
    queue: Queue,
}

impl Voice {
    fn new(pid: u32, sessions: Vec<Session>) -> Result<Self> {
        let capture = Capture::of(pid)?;
        // SAFETY: A plain call on a live COM object.
        unsafe { capture.client.Start()? };
        Ok(Self {
            pid,
            hushed: sessions
                .into_iter()
                .map(Hushed::new)
                .collect::<Result<_>>()?,
            capture,
            guard: Guard::new(),
            queue: Queue::default(),
        })
    }

    /// Takes what has come. `packet` is only kept for its memory.
    fn listen(&mut self, packet: &mut Vec<[f32; 2]>, now: Instant) -> Result<()> {
        packet.clear();
        self.capture.take(packet)?;
        if packet.is_empty() {
            return Ok(());
        }
        let volume: f32 = self.hushed.iter().map(|hushed| hushed.before).sum();
        if self.guard.run(packet, volume) == Heard::TooLoud {
            self.follow()?;
        }
        self.queue.waiting.extend(packet.iter());
        self.queue.last = Some(now);
        Ok(())
    }

    fn follow(&mut self) -> Result<()> {
        self.hushed.iter_mut().try_for_each(Hushed::follow)
    }

    fn closed(&self) -> bool {
        self.hushed.iter().all(|hushed| {
            // SAFETY: A plain query of a live COM object.
            unsafe { hushed.session.control.GetState() }
                .is_ok_and(|state| state == AudioSessionStateExpired)
        })
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        // SAFETY: A plain call on a live COM object.
        unsafe {
            let _ = self.capture.client.Stop();
        }
    }
}

/// Takes in the apps that have begun to play.
fn gather(device: &IMMDevice, voices: &mut Vec<Voice>) -> Result<()> {
    let known = |voices: &[Voice], session: &Session| {
        voices.iter().any(|voice| {
            voice
                .hushed
                .iter()
                .any(|hushed| hushed.session.entry == session.entry)
        })
    };
    let new: Vec<_> = sessions(device)?
        .into_iter()
        .filter(|session| session.active() && !known(voices, session))
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    let parents = parents();
    let mut groups: Vec<(u32, Vec<Session>)> = Vec::new();
    for session in new {
        let pid = session.pid;
        // Windows gives us the sound of a process with all it has started. One
        // that is heard already must not be a second time.
        if let Some(voice) = voices
            .iter_mut()
            .find(|voice| voice.pid == pid || is_under(pid, voice.pid, &parents))
        {
            voice.hushed.push(Hushed::new(session)?);
            continue;
        }
        // And one that started an app we have stays as it is. Explorer starts
        // nearly everything.
        let explorer = crate::tracker::process_image(pid)
            .is_none_or(|image| image.to_ascii_lowercase().ends_with("\\explorer.exe"));
        if explorer || voices.iter().any(|voice| is_under(voice.pid, pid, &parents)) {
            continue;
        }
        match groups
            .iter_mut()
            .find(|(top, _)| *top == pid || is_under(pid, *top, &parents))
        {
            Some((_, group)) => group.push(session),
            None => groups.push((pid, vec![session])),
        }
    }
    // Found before the one that started it: they become one.
    for at in (0..groups.len()).rev() {
        let pid = groups[at].0;
        if let Some(top) = (0..groups.len()).find(|&top| is_under(pid, groups[top].0, &parents)) {
            let sessions = std::mem::take(&mut groups[at].1);
            groups[top].1.extend(sessions);
        }
    }
    for (pid, sessions) in groups.into_iter().filter(|(_, sessions)| !sessions.is_empty()) {
        // One that cannot be listened to plays as it did.
        match Voice::new(pid, sessions) {
            Ok(voice) => voices.push(voice),
            Err(error) => crate::log::line(&format!("ses yükseltme: {pid}: {error}")),
        }
    }
    Ok(())
}

/// Plays `source` louder until told to stop, the app closes or the sound goes to
/// other speakers.
fn boost(source: &Source, level: &AtomicU32, lift: &mut Option<Lift>) -> Result<()> {
    const LOOK: Duration = Duration::from_millis(400);
    let (device, device_id) = speakers()?;
    let mut asked = level.load(Ordering::Relaxed);
    let mut gain = asked as f32 / 100.0;
    if asked == 0 {
        return Ok(());
    }
    if *source == Source::All {
        if lift.as_ref().is_none_or(|lift| lift.device != device_id) {
            *lift = Some(Lift::of(&device, &device_id)?);
        }
        if let Some(lift) = lift.as_mut() {
            gain = lift.to(asked)?;
        }
        // The speakers alone do it.
        while gain < 1.01 {
            std::thread::sleep(Duration::from_millis(50));
            if level.load(Ordering::Relaxed) != asked || speakers()?.1 != device_id {
                return Ok(());
            }
        }
    }
    let mut voices = Vec::new();
    match source {
        Source::App(name) => {
            let sessions = find(&device, name)?;
            voices.push(Voice::new(sessions[0].pid, sessions)?);
        }
        Source::All => gather(&device, &mut voices)?,
    }
    let mut output = Output::on(&device)?;
    let mut master = Master::new();
    let (mut packet, mut mix) = (Vec::with_capacity(4 * PACKET), Vec::with_capacity(4 * PACKET));
    // Without it we are only as loud as Windows lets us be.
    // SAFETY: Always succeeds.
    let echo = Capture::of(unsafe { GetCurrentProcessId() }).ok();
    let (mut heard, mut loss) = (Vec::with_capacity(4 * PACKET), Loss::known(&device_id));
    // SAFETY: COM calls on live objects.
    unsafe {
        if let Some(echo) = &echo {
            echo.client.Start()?;
        }
        output.client.Start()?;
    }
    let mut looked = Instant::now();
    let mut round = 0u32;
    let result = loop {
        let events: Vec<_> = voices
            .iter()
            .map(|voice| voice.capture.event.0)
            .take(64)
            .collect();
        if events.is_empty() {
            std::thread::sleep(Duration::from_millis(50));
        } else {
            // A paused app sends nothing. What is left is played meanwhile.
            let some = voices.iter().any(|voice| !voice.queue.waiting.is_empty());
            // SAFETY: Events of ours.
            unsafe { WaitForMultipleObjects(&events, false, if some { 10 } else { 100 }) };
        }
        let now = Instant::now();
        let percent = level.load(Ordering::Relaxed);
        if percent == 0 {
            gain = 0.0;
        } else if percent != asked {
            asked = percent;
            gain = match lift.as_mut() {
                Some(lift) => lift.to(percent)?,
                None => percent as f32 / 100.0,
            };
        }
        // An app that has closed takes its sound along.
        voices.retain_mut(|voice| voice.listen(&mut packet, now).is_ok());
        let (room, ahead) = output.room()?;
        mix.clear();
        let cushion = if ahead == 0 { CUSHION } else { 0 };
        mix_into(
            &mut mix,
            voices.iter_mut().map(|voice| &mut voice.queue),
            room - cushion.min(room),
            now,
        );
        if percent == 0 && (mix.is_empty() || master.silent()) {
            // Our last sound first, then the apps themselves again.
            std::thread::sleep(Duration::from_millis(40));
            break Ok(());
        }
        if !mix.is_empty() {
            master.wanted_back = 1.0 / loss.factor;
            master.run(&mut mix, gain);
            if cushion > 0 {
                // Nothing left to play, or not begun. Packets come a little
                // early or late, and without this each late one is a gap.
                output.play(&[[0.0; 2]; CUSHION])?;
            }
            output.play(&mix)?;
        }
        if let Some(echo) = &echo {
            heard.clear();
            echo.take(&mut heard)?;
            loss.compare(&mix, &heard);
        }
        round = round.wrapping_add(1);
        if round.is_multiple_of(5) {
            voices.retain_mut(|voice| voice.follow().is_ok());
        }
        if now.duration_since(looked) >= LOOK {
            looked = now;
            voices.retain(|voice| !voice.closed());
            let gone = voices.is_empty() && *source != Source::All;
            if gone || speakers()?.1 != device_id {
                break Ok(());
            }
            if *source == Source::All {
                gather(&device, &mut voices)?;
            }
        }
    };
    // SAFETY: As above.
    unsafe {
        let _ = output.client.Stop();
        if let Some(echo) = &echo {
            let _ = echo.client.Stop();
        }
    }
    if level.load(Ordering::Relaxed) == 0 {
        // Down again before the apps are heard at their own volume.
        *lift = None;
    }
    result
}

/* ------------------------------------------------------------------- Sound */

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Heard {
    Fine,
    /// The app is not turned down any more: someone used the mixer.
    TooLoud,
}

/// What Windows takes off a sound on its way to the speakers.
///
/// Some systems play everything at a fraction of its level (0.21 on the one
/// this was found on). The app has lost that much before we get its sound, and
/// ours would lose it once more. So we listen to ourselves and make up for it.
struct Loss {
    /// The speakers it is of.
    device: String,
    factor: f32,
    sent: f64,
    heard: f64,
    frames: usize,
    last: Option<f32>,
}

/// The factor found last and for which speakers, so the next start has it at
/// once. Others may lose nothing, and making up for it there would be a bang.
fn loss_note() -> Option<PathBuf> {
    note().map(|path| path.with_file_name("boost-loss"))
}

fn parse_loss(text: &str, device: &str) -> Option<f32> {
    let (factor, id) = text.trim_end().split_once('\t')?;
    let factor: f32 = factor.parse().ok()?;
    (id == device && (Loss::LEAST..=1.0).contains(&factor)).then_some(factor)
}

impl Loss {
    /// Half a second, so that the way there and back hardly counts.
    const WINDOW: usize = 50 * PACKET;
    /// Less than this is a sound that went elsewhere, and making up for it
    /// would be a bang.
    const LEAST: f32 = 0.15;

    fn known(device: &str) -> Self {
        let factor = loss_note()
            .and_then(|path| fs::read_to_string(path).ok())
            .and_then(|text| parse_loss(&text, device));
        Self::new(device, factor.unwrap_or(1.0))
    }

    fn new(device: &str, factor: f32) -> Self {
        Self {
            device: device.to_owned(),
            factor,
            sent: 0.0,
            heard: 0.0,
            frames: 0,
            last: None,
        }
    }

    fn compare(&mut self, sent: &[[f32; 2]], heard: &[[f32; 2]]) {
        let power = |sound: &[[f32; 2]]| -> f64 {
            sound
                .iter()
                .map(|[left, right]| f64::from(left * left + right * right))
                .sum()
        };
        self.sent += power(sent);
        self.heard += power(heard);
        self.frames += sent.len();
        if self.frames < Self::WINDOW {
            return;
        }
        let loud_enough = self.sent / self.frames as f64 > 1e-8;
        let ratio = (self.heard / self.sent.max(f64::MIN_POSITIVE)).sqrt() as f32;
        (self.sent, self.heard, self.frames) = (0.0, 0.0, 0);
        let near = |a: f32, b: f32| (a / b - 1.0).abs() < 0.1;
        // Trusted once two in a row agree.
        let last = self.last.take();
        if !loud_enough || !(Self::LEAST..1.2).contains(&ratio) {
            return;
        }
        self.last = Some(ratio);
        if let Some(last) = last
            && near(ratio, last)
        {
            let both = ((ratio + last) / 2.0).min(1.0);
            // Small differences are the music's, not Windows'.
            if near(both, self.factor) {
                self.factor += (both - self.factor) * 0.2;
            } else {
                self.factor = both;
                if let Some(path) = loss_note() {
                    let _ = fs::write(path, format!("{both}\t{}", self.device));
                }
            }
        }
    }
}

/// Undoes [`HUSH`] for one app and watches that it is hushed.
struct Guard {
    /// From 0 to 1, as the app comes in.
    fade: f32,
    /// The loudest a hushed app can be.
    most: f32,
    /// Frames still to be left out, while what comes may be from before the app
    /// was turned down.
    wait: usize,
}

impl Guard {
    /// 80 ms, more than Windows ever has in flight.
    const WAIT: usize = 8 * PACKET;

    fn new() -> Self {
        Self {
            fade: 0.0,
            most: 0.0,
            wait: Self::WAIT,
        }
    }

    fn run(&mut self, sound: &mut [[f32; 2]], volume: f32) -> Heard {
        let mut heard = Heard::Fine;
        // An app turned down cannot be louder than this. Louder means that it is
        // not, and a hundred times that would be a bang.
        let most = HUSH * volume.max(0.05) * 1.6;
        for frame in sound {
            // Turned down further, it is on its way at the old volume for a bit.
            self.most = most.max(self.most + (most - self.most) * 0.000_2);
            let peak = frame[0].abs().max(frame[1].abs());
            if peak > self.most && self.wait == 0 {
                self.fade = 0.0;
                self.wait = Self::WAIT;
                heard = Heard::TooLoud;
            }
            if self.wait > 0 {
                self.wait -= 1;
                *frame = [0.0; 2];
                continue;
            }
            self.fade += (1.0 - self.fade) * 0.002;
            *frame = frame.map(|part| part * self.fade / HUSH);
        }
        heard
    }
}

/// Adds the gain asked for to all of it and limits.
struct Master {
    gain: f32,
    /// Makes up for [`Loss`], before the limiter: should Windows stop taking
    /// that off, what we send is still within the ceiling.
    back: f32,
    wanted_back: f32,
    limiter: Limiter,
}

impl Master {
    fn new() -> Self {
        Self {
            gain: 0.0,
            back: 1.0,
            wanted_back: 1.0,
            limiter: Limiter::new(),
        }
    }

    fn silent(&self) -> bool {
        self.gain < 0.001
    }

    fn run(&mut self, sound: &mut [[f32; 2]], wanted: f32) {
        for frame in sound {
            // Reaches a new volume in about 50 ms, without a click.
            self.gain += (wanted - self.gain) * 0.002;
            self.back += (self.wanted_back - self.back) * 0.002;
            let louder = self.gain * self.back;
            *frame = self.limiter.next(frame.map(|part| part * louder));
        }
    }
}

/// Keeps peaks under [`CEILING`]. It turns down before a peak and lets go after
/// it: quickly of a single one, slowly of music that is loud all along, which
/// keeps its shape that way. Nothing is ever cut off.
struct Limiter {
    /// The sound of the last [`AHEAD`] frames, still to come out.
    delay: VecDeque<[f32; 2]>,
    /// The smallest gain any of them or of the [`HOLD`] before them needs is in
    /// front: (frame, gain), rising.
    needed: VecDeque<(u64, f32)>,
    held: f32,
    /// What the music has needed over the last second or so.
    usual: f32,
    /// The last [`AHEAD`] values of `held`, and their sum.
    past: VecDeque<f32>,
    sum: f64,
    frame: u64,
}

impl Limiter {
    fn new() -> Self {
        Self {
            delay: VecDeque::from(vec![[0.0; 2]; AHEAD - 1]),
            needed: VecDeque::new(),
            held: 1.0,
            usual: 1.0,
            past: VecDeque::from(vec![1.0; AHEAD]),
            sum: AHEAD as f64,
            frame: 0,
        }
    }

    fn next(&mut self, input: [f32; 2]) -> [f32; 2] {
        let peak = input[0].abs().max(input[1].abs());
        let need = if peak > CEILING { CEILING / peak } else { 1.0 };
        while self.needed.back().is_some_and(|(_, other)| *other >= need) {
            self.needed.pop_back();
        }
        self.needed.push_back((self.frame, need));
        while self
            .needed
            .front()
            .is_some_and(|(frame, _)| frame + ((AHEAD + HOLD) as u64) <= self.frame)
        {
            self.needed.pop_front();
        }
        let least = self.needed.front().map_or(1.0, |(_, need)| *need);
        let after = |seconds: f32| 1.0 / (seconds * RATE as f32);
        let pace = after(if least < self.usual { 0.4 } else { 1.5 });
        self.usual += (least - self.usual) * pace;
        let pace = after(if self.held < self.usual { 0.12 } else { 1.5 });
        self.held = (self.held + (1.0 - self.held) * pace).min(least);
        self.past.push_back(self.held);
        self.sum += f64::from(self.held) - f64::from(self.past.pop_front().unwrap_or(1.0));
        self.frame += 1;
        self.delay.push_back(input);
        let gain = (self.sum / AHEAD as f64) as f32;
        self.delay
            .pop_front()
            .unwrap_or_default()
            // Only for what rounding adds.
            .map(|part| (part * gain).clamp(-CEILING, CEILING))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frames: usize, height: f32) -> Vec<[f32; 2]> {
        (0..frames)
            .map(|at| [(at as f32 * 0.13).sin() * height; 2])
            .collect()
    }

    fn peak(sound: &[[f32; 2]]) -> f32 {
        sound.iter().fold(0.0, |most, frame| most.max(frame[0].abs()))
    }

    /// One app through all of it.
    struct Amplifier {
        guard: Guard,
        master: Master,
    }

    impl Amplifier {
        fn new() -> Self {
            Self {
                guard: Guard::new(),
                master: Master::new(),
            }
        }

        fn run(&mut self, sound: &mut [[f32; 2]], volume: f32, wanted: f32) -> Heard {
            let heard = self.guard.run(sound, volume);
            self.master.run(sound, wanted);
            heard
        }
    }

    /// What is in `sound` besides a wave of `turn` radians a frame, in percent.
    fn dirt(sound: &[[f32; 2]], turn: f64) -> f64 {
        let (mut all, mut cos, mut sin) = (0.0, 0.0, 0.0);
        for (at, [left, _]) in sound.iter().enumerate() {
            let left = f64::from(*left);
            all += left * left;
            cos += left * (at as f64 * turn).cos();
            sin += left * (at as f64 * turn).sin();
        }
        let wave = 2.0 * (cos * cos + sin * sin) / sound.len() as f64;
        100.0 * ((all - wave).max(0.0) / wave).sqrt()
    }

    #[test]
    fn deep_bass_three_times_as_loud_stays_a_clean_wave() {
        for hertz in [40.0, 50.0, 80.0, 200.0] {
            let turn = std::f64::consts::TAU * hertz / f64::from(RATE);
            let mut limiter = Limiter::new();
            let sound: Vec<_> = (0..3 * RATE)
                .map(|at| limiter.next([(f64::from(at) * turn).sin() as f32 * 2.7; 2]))
                .collect();
            let steady = &sound[2 * RATE as usize..];
            assert!(dirt(steady, turn) < 0.05, "{hertz}: {}", dirt(steady, turn));
            assert!(peak(steady) > 0.95 * CEILING, "{hertz}");
        }
    }

    #[test]
    fn everything_is_lifted_by_the_speakers_first() {
        let near = |a: (f32, f32), b: (f32, f32)| (a.0 - b.0).abs() < 0.02 && (a.1 - b.1).abs() < 0.01;
        assert!(near(lifted(-20.0, 0.0, 200), (-13.98, 1.0)));
        assert!(near(lifted(-6.02, 0.0, 300), (0.0, 1.5)));
        assert!(near(lifted(0.0, 0.0, 300), (0.0, 3.0)));
        assert!(near(lifted(-9.0, 0.0, 100), (-9.0, 1.0)));
    }

    #[test]
    fn apps_are_mixed_without_gaps_and_a_silent_one_holds_nobody_up() {
        let now = Instant::now();
        let queue = |frames, height, ago| Queue {
            waiting: tone(frames, height).into(),
            last: now.checked_sub(Duration::from_millis(ago)),
        };
        let mut mix = Vec::new();
        // The second one's packet is late: its share is waited for.
        let mut both = [queue(480, 0.2, 0), queue(200, 0.1, 12)];
        mix_into(&mut mix, both.iter_mut(), 1920, now);
        assert_eq!((mix.len(), both[0].waiting.len(), both[1].waiting.len()), (200, 280, 0));
        assert!((mix[10][0] - (10.0f32 * 0.13).sin() * 0.3).abs() < 1e-6);
        // It has stopped: the first plays on alone.
        both[1].last = now.checked_sub(Duration::from_millis(60));
        mix.clear();
        mix_into(&mut mix, both.iter_mut(), 1920, now);
        assert_eq!(mix.len(), 280);
        // Never more than there is room for.
        mix.clear();
        mix_into(&mut mix, [queue(960, 0.2, 0)].iter_mut(), 100, now);
        assert_eq!(mix.len(), 100);
    }

    #[test]
    fn turning_the_app_down_is_no_alarm() {
        let mut amplifier = Amplifier::new();
        amplifier.run(&mut tone(48_000, 0.9 * HUSH), 1.0, 2.0);
        // Still on its way at the old volume.
        assert_eq!(amplifier.run(&mut tone(2 * PACKET, 0.9 * HUSH), 0.3, 2.0), Heard::Fine);
        assert_eq!(amplifier.run(&mut tone(48_000, 0.27 * HUSH), 0.3, 2.0), Heard::Fine);
    }

    #[test]
    fn a_quiet_song_gets_exactly_as_loud_as_asked() {
        let mut amplifier = Amplifier::new();
        let mut sound = tone(48_000, 0.2 * HUSH);
        assert_eq!(amplifier.run(&mut sound, 1.0, 3.0), Heard::Fine);
        let loud = peak(&sound[40_000..]);
        assert!((loud - 0.6).abs() < 0.01, "{loud}");
    }

    #[test]
    fn a_loud_song_stays_under_the_ceiling_and_keeps_its_shape() {
        let mut limiter = Limiter::new();
        let mut before = 0.0f32;
        let input = [tone(9_600, 0.3), tone(9_600, 3.0), tone(5 * 48_000, 0.3)].concat();
        for (at, frame) in input.iter().enumerate() {
            let gain = (limiter.sum / AHEAD as f64) as f32;
            let out = limiter.next(*frame);
            assert!(out[0].abs() <= CEILING, "{at}");
            // The gain moves in small steps: no click, no cut peaks.
            assert!(at == 0 || (gain - before).abs() < 0.01, "{at}");
            before = gain;
        }
        // And it lets go again.
        assert!(limiter.sum / AHEAD as f64 > 0.95);
    }

    #[test]
    fn what_windows_takes_off_is_found_and_silence_is_not_mistaken_for_it() {
        let mut loss = Loss::new("", 1.0);
        let (sent, quiet) = (tone(PACKET, 0.5), tone(PACKET, 0.5 * 0.21));
        let silence = vec![[0.0; 2]; PACKET];
        for _ in 0..200 {
            loss.compare(&sent, &silence);
            loss.compare(&silence, &silence);
        }
        assert_eq!(loss.factor, 1.0);
        for _ in 0..200 {
            loss.compare(&sent, &quiet);
        }
        assert!((loss.factor - 0.21).abs() < 0.005, "{}", loss.factor);
    }

    #[test]
    fn making_up_for_windows_never_goes_over_the_ceiling() {
        let mut amplifier = Amplifier::new();
        amplifier.master.wanted_back = 4.7;
        let mut sound = tone(48_000, 0.9 * HUSH);
        amplifier.run(&mut sound, 1.0, 3.0);
        assert!(peak(&sound) <= CEILING);
        assert!(peak(&sound[40_000..]) > 0.8 * CEILING);
    }

    #[test]
    fn the_mixer_turned_up_by_hand_is_silence_not_a_bang() {
        let mut amplifier = Amplifier::new();
        let mut before = tone(48_000, 0.2 * HUSH);
        amplifier.run(&mut before, 1.0, 3.0);
        let mut sound = tone(PACKET, 0.8);
        assert_eq!(amplifier.run(&mut sound, 1.0, 3.0), Heard::TooLoud);
        // What was under way before comes out, and nothing after it.
        assert!(peak(&sound) <= 1.01 * peak(&before[40_000..]));
        assert!(peak(&sound[AHEAD + 30..]) == 0.0);
    }

    #[test]
    fn the_start_waits_for_the_app_to_be_turned_down() {
        let mut amplifier = Amplifier::new();
        let mut sound = tone(Guard::WAIT, 0.9);
        assert_eq!(amplifier.run(&mut sound, 1.0, 2.0), Heard::Fine);
        assert!(peak(&sound) == 0.0);
    }

    /// Needs speakers and an app that plays: its name is in BOOST_SOURCE.
    #[test]
    #[ignore = "plays sound"]
    fn an_app_is_boosted_and_gets_its_volume_back() {
        let source = std::env::var("BOOST_SOURCE").unwrap_or_default();
        println!("pid {}", std::process::id());
        let what = if source == "*" { Source::All } else { Source::App(source.clone()) };
        let percent = std::env::var("BOOST_PERCENT").ok().and_then(|text| text.parse().ok());
        let booster = Booster::start(what, percent.unwrap_or(300));
        std::thread::sleep(Duration::from_secs(4));
        assert!(source == "*" || !read_note().is_empty(), "never turned down");
        let since = std::time::Instant::now();
        drop(booster);
        println!("stopped in {} ms", since.elapsed().as_millis());
        assert!(read_note().is_empty(), "the volume was not put back");
    }

    /// As above: the slider of an app sets the app's own volume, also while it is
    /// held down to be made louder.
    #[test]
    #[ignore = "plays sound"]
    fn an_apps_own_volume_is_set_and_kept_through_a_boost() {
        let source = std::env::var("BOOST_SOURCE").unwrap_or_default();
        // SAFETY: This thread's own COM apartment, for the whole test.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mixer = || {
            let (device, _) = speakers().expect("speakers");
            let found = find(&device, &source).expect("an app that plays");
            // SAFETY: A plain query of a live COM object.
            unsafe { found[0].volume.GetMasterVolume() }.expect("its volume")
        };
        let before = mixer();
        let app = AppVolume::of(&source).expect("an app that plays");
        app.set_percent(40);
        assert_eq!(app.get(), Some((40, false)));
        assert!((mixer() - 0.4).abs() < 0.01);

        let booster = Booster::start(Source::App(source.clone()), 300);
        std::thread::sleep(Duration::from_secs(1));
        assert!(mixer() < 0.05, "not turned down");
        assert_eq!(app.get(), Some((40, false)), "shows how far it is held down");
        app.set_percent(60);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(app.get(), Some((60, false)));
        assert!(mixer() < 0.05, "let go by the slider");
        drop(booster);
        assert!((mixer() - 0.6).abs() < 0.01, "{} after it", mixer());
        app.set_percent((before * 100.0).round() as u8);
    }

    /// As above: speakers left turned up by a crash are turned down again.
    #[test]
    #[ignore = "plays sound"]
    fn raised_speakers_are_put_back_after_a_crash() {
        // SAFETY: As above.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let (device, id) = speakers().expect("speakers");
        let mut lift = Lift::of(&device, &id).expect("their volume");
        // SAFETY: A plain call on a live COM object.
        unsafe { lift.volume.SetMasterVolumeLevelScalar(0.3, std::ptr::null()) }.expect("set");
        let first = lift.before;
        let volume = lift.volume.clone();
        // SAFETY: As above.
        let level = || unsafe { volume.GetMasterVolumeLevel() }.expect("level");
        let start = level();
        lift.now = start;
        lift.before = start;
        lift.to(150).expect("raised");
        assert!(level() > start + 1.0, "not raised");
        std::mem::forget(lift);
        restore();
        assert!((level() - start).abs() < 0.4, "{} from {start}", level());
        assert!(lift_note().is_some_and(|path| !path.exists()));
        // SAFETY: As above.
        let _ = unsafe { volume.SetMasterVolumeLevel(first, std::ptr::null()) };
    }

    #[test]
    fn notes_are_only_for_the_speakers_they_name() {
        assert_eq!(parse_lift("-8.5\t-0.5\t{0.0}.{a}"), Some((-8.5, -0.5, "{0.0}.{a}")));
        assert_eq!(parse_lift("-0.5\t-8.5\tx"), None);
        assert_eq!(parse_lift("NaN\t0\tx"), None);
        assert_eq!(parse_lift("-8.5"), None);
        assert_eq!(parse_loss("0.21\ta", "a"), Some(0.21));
        assert_eq!(parse_loss("0.21\ta", "b"), None);
        assert_eq!(parse_loss("0.001\ta", "a"), None);
        assert_eq!(parse_loss("", "a"), None);
    }

    #[test]
    fn players_are_found_by_their_program() {
        assert!(is_source(r"C:\Spotify\Spotify.exe", "Spotify"));
        assert!(is_source(r"C:\Edge\msedge.exe", "Microsoft Edge"));
        assert!(is_source(r"C:\Chrome\chrome.exe", "Google Chrome"));
        assert!(is_source(r"C:\Brave\brave.exe", "Brave"));
        assert!(!is_source(r"C:\Discord\Discord.exe", "Spotify"));
        assert!(!is_source(r"C:\Discord\Discord.exe", ""));
    }

    #[test]
    fn a_damaged_note_changes_no_volume() {
        let id = r"{0.0.0}|\Device\Spotify.exe%b{0}";
        assert_eq!(parse_note(&format!("0.8\t{id}\n7\tx\nabc\n")), [(0.8, id.to_owned())]);
    }
}
