//! Makes one app louder than Windows can.
//!
//! An app's volume ends at 100%. So the app is turned down to where it cannot
//! be heard, its sound is taken from Windows as numbers, made louder and played
//! by us. A limiter that sees each peak coming turns it down smoothly, so loud
//! passages do not crackle.
//!
//! Windows remembers the volume of an app for good. What it was is written down
//! before it is touched, and put back by [`restore`] if we could not.

use std::{
    collections::VecDeque,
    ffi::c_void,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
        mpsc::{Sender, channel},
    },
    thread::JoinHandle,
    time::Duration,
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, E_FAIL, HANDLE, WAIT_OBJECT_0},
        Media::Audio::{
            AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, ActivateAudioInterfaceAsync,
            AudioSessionStateActive, AudioSessionStateExpired,
            Endpoints::IAudioMeterInformation, IActivateAudioInterfaceAsyncOperation,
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
            Threading::{CreateEventW, GetCurrentProcessId, WaitForSingleObject},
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
/// 10 ms of sound, what Windows hands over at a time.
const PACKET: usize = 480;
/// What is kept in front of the speakers.
const CUSHION: usize = 2 * PACKET;

/// One app being made louder. Dropped, the app sounds as before.
pub struct Booster {
    source: String,
    /// In percent; 0 asks the thread to stop.
    level: Arc<AtomicU32>,
    thread: Option<JoinHandle<()>>,
}

impl Booster {
    /// `source` is the name of the program, as "Spotify".
    #[must_use]
    pub fn start(source: &str, percent: u32) -> Self {
        let level = Arc::new(AtomicU32::new(percent));
        let (name, wanted) = (source.to_owned(), level.clone());
        let thread = std::thread::Builder::new()
            .name("boost".into())
            .spawn(move || run(&name, &wanted))
            .ok();
        Self {
            source: source.to_owned(),
            level,
            thread,
        }
    }

    #[must_use]
    pub fn source(&self) -> &str {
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

fn run(source: &str, level: &AtomicU32) {
    // SAFETY: This thread's own COM apartment, left once everything is dropped.
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
    }
    let mut told = false;
    while level.load(Ordering::Relaxed) != 0 {
        // Ends as well when the app closes or the sound moves to other speakers.
        if let Err(error) = boost(source, level)
            && !std::mem::replace(&mut told, true)
        {
            crate::log::line(&format!("ses yükseltme: {error}"));
        }
        for _ in 0..10 {
            if level.load(Ordering::Relaxed) == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    restore_sessions();
    // SAFETY: Balances the call above.
    unsafe { CoUninitialize() };
}

fn failed(what: &str) -> Error {
    Error::new(E_FAIL, what)
}

/* --------------------------------------------------------------- Sessions */

/// One app's entry in the volume mixer.
struct Session {
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    pid: u32,
    id: String,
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

/// The entry of `source`: the one that plays, if it has several.
fn find(device: &IMMDevice, source: &str) -> Result<Session> {
    sessions(device)?
        .into_iter()
        .filter(|session| {
            crate::tracker::process_image(session.pid)
                .is_some_and(|image| is_source(&image, source))
        })
        .max_by(|a, b| (a.active(), a.peak()).partial_cmp(&(b.active(), b.peak())).unwrap_or(std::cmp::Ordering::Equal))
        .ok_or_else(|| failed("çalan uygulama ses karıştırıcısında yok"))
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

/// The volume `session` really has, which is the one noted if we turned it down
/// before, and a note of it. Nothing is touched unless that could be written.
fn remember(session: &Session) -> Result<f32> {
    let mut notes = read_note();
    if let Some((volume, _)) = notes.iter().find(|(_, id)| *id == session.id) {
        return Ok(*volume);
    }
    // SAFETY: A plain query of a live COM object.
    let volume = unsafe { session.volume.GetMasterVolume()? };
    notes.push((volume, session.id.clone()));
    write_note(&notes).map_err(|error| failed(&error.to_string()))?;
    Ok(volume)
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
    if note().is_none_or(|path| !path.exists()) {
        return;
    }
    let _ = std::thread::spawn(|| {
        // SAFETY: This thread's own COM apartment.
        unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() {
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

    /// Waits for sound and adds it to `into`. A paused app sends none.
    fn read(&self, into: &mut Vec<[f32; 2]>) -> Result<()> {
        // SAFETY: An event of ours.
        if unsafe { WaitForSingleObject(self.event.0, 100) } != WAIT_OBJECT_0 {
            return Ok(());
        }
        self.take(into)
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
    waiting: VecDeque<[f32; 2]>,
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
                waiting: VecDeque::new(),
            })
        }
    }

    fn play(&mut self, sound: &[[f32; 2]]) -> Result<()> {
        self.waiting.extend(sound);
        // Behind by more than this, the picture of a video would run ahead.
        let late = self.waiting.len().saturating_sub(2 * PACKET);
        self.waiting.drain(..late);
        // SAFETY: Only the frames asked for are written, then handed over.
        unsafe {
            let ahead = self.client.GetCurrentPadding()?;
            if ahead == 0 && !self.waiting.is_empty() {
                // Nothing left to play, or not begun. Packets come a little
                // early or late, and without this each late one is a gap.
                for _ in 0..CUSHION {
                    self.waiting.push_front([0.0; 2]);
                }
            }
            let free = self.room - ahead.min(self.room);
            let frames = (free as usize).min(self.waiting.len());
            if frames == 0 {
                return Ok(());
            }
            let buffer = self.render.GetBuffer(frames as u32)?.cast::<[f32; 2]>();
            for (at, frame) in self.waiting.drain(..frames).enumerate() {
                buffer.add(at).write_unaligned(frame);
            }
            self.render.ReleaseBuffer(frames as u32, 0)
        }
    }
}

/// Turns the app down for as long as it lives.
struct Hushed<'a> {
    session: &'a Session,
    /// The volume it had.
    before: f32,
}

impl<'a> Hushed<'a> {
    fn new(session: &'a Session) -> Result<Self> {
        let hushed = Self {
            before: remember(session)?,
            session,
        };
        hushed.again()?;
        Ok(hushed)
    }

    fn again(&self) -> Result<()> {
        // SAFETY: A plain call on a live COM object.
        unsafe {
            self.session
                .volume
                .SetMasterVolume(self.before * HUSH, std::ptr::null())
        }
    }
}

impl Drop for Hushed<'_> {
    fn drop(&mut self) {
        // SAFETY: As above.
        let back = unsafe {
            self.session
                .volume
                .SetMasterVolume(self.before, std::ptr::null())
        };
        // Of an app that has closed, Windows keeps the old one: the note stays.
        // SAFETY: As above.
        let closed = unsafe { self.session.control.GetState() }
            .is_ok_and(|state| state == AudioSessionStateExpired);
        if back.is_ok() && !closed {
            let mut notes = read_note();
            notes.retain(|(_, id)| *id != self.session.id);
            let _ = write_note(&notes);
        }
    }
}

/// Plays `source` louder until told to stop, the app closes or the sound goes to
/// other speakers.
fn boost(source: &str, level: &AtomicU32) -> Result<()> {
    let (device, device_id) = speakers()?;
    let session = find(&device, source)?;
    let capture = Capture::of(session.pid)?;
    let mut output = Output::on(&device)?;
    let mut amplifier = Amplifier::new();
    let (mut sound, mut packets) = (Vec::with_capacity(4 * PACKET), 0u32);
    // Without it we are only as loud as Windows lets us be.
    // SAFETY: Always succeeds.
    let echo = Capture::of(unsafe { GetCurrentProcessId() }).ok();
    let (mut heard, mut loss) = (Vec::with_capacity(4 * PACKET), Loss::known());
    let hushed = Hushed::new(&session)?;
    // SAFETY: COM calls on live objects.
    unsafe {
        capture.client.Start()?;
        if let Some(echo) = &echo {
            echo.client.Start()?;
        }
        output.client.Start()?;
    }
    loop {
        let percent = level.load(Ordering::Relaxed);
        if percent == 0 && amplifier.silent() {
            // Our last sound first, then the app itself again.
            std::thread::sleep(Duration::from_millis(40));
            break;
        }
        sound.clear();
        capture.read(&mut sound)?;
        if percent == 0 && sound.is_empty() {
            break;
        }
        amplifier.wanted_back = 1.0 / loss.factor;
        if amplifier.run(&mut sound, hushed.before, percent as f32 / 100.0) == Heard::TooLoud {
            hushed.again()?;
        }
        output.play(&sound)?;
        if let Some(echo) = &echo {
            heard.clear();
            echo.take(&mut heard)?;
            loss.compare(&sound, &heard);
        }
        packets += 1;
        if packets.is_multiple_of(100) {
            // SAFETY: As above.
            let state = unsafe { session.control.GetState()? };
            if state == AudioSessionStateExpired || speakers()?.1 != device_id {
                break;
            }
        }
    }
    // SAFETY: As above.
    unsafe {
        let _ = output.client.Stop();
        let _ = capture.client.Stop();
        if let Some(echo) = &echo {
            let _ = echo.client.Stop();
        }
    }
    drop(hushed);
    Ok(())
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
    factor: f32,
    sent: f64,
    heard: f64,
    frames: usize,
    last: Option<f32>,
}

/// The factor found last, as bits, so the next start has it at once.
static KNOWN: AtomicU32 = AtomicU32::new(1.0f32.to_bits());

impl Loss {
    /// Half a second, so that the way there and back hardly counts.
    const WINDOW: usize = 50 * PACKET;
    /// Less than this is a sound that went elsewhere, and making up for it
    /// would be a bang.
    const LEAST: f32 = 0.15;

    fn known() -> Self {
        Self {
            factor: f32::from_bits(KNOWN.load(Ordering::Relaxed)),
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
            let step = if near(both, self.factor) { 0.2 } else { 1.0 };
            self.factor += (both - self.factor) * step;
            KNOWN.store(self.factor.to_bits(), Ordering::Relaxed);
        }
    }
}

/// Undoes [`HUSH`], adds the gain asked for and limits.
struct Amplifier {
    gain: f32,
    /// Makes up for [`Loss`], before the limiter: should Windows stop taking
    /// that off, what we send is still within the ceiling.
    back: f32,
    wanted_back: f32,
    /// Frames still to be left out, while what comes may be from before the app
    /// was turned down.
    wait: usize,
    limiter: Limiter,
}

impl Amplifier {
    /// 80 ms, more than Windows ever has in flight.
    const WAIT: usize = 8 * PACKET;

    fn new() -> Self {
        Self {
            gain: 0.0,
            back: 1.0,
            wanted_back: 1.0,
            wait: Self::WAIT,
            limiter: Limiter::new(),
        }
    }

    fn silent(&self) -> bool {
        self.gain < 0.001
    }

    fn run(&mut self, sound: &mut [[f32; 2]], volume: f32, wanted: f32) -> Heard {
        let mut heard = Heard::Fine;
        // An app turned down cannot be louder than this. Louder means that it is
        // not, and a hundred times that would be a bang.
        let most = HUSH * volume.max(0.05) * 1.6;
        for frame in sound {
            let peak = frame[0].abs().max(frame[1].abs());
            if peak > most && self.wait == 0 {
                self.gain = 0.0;
                self.wait = Self::WAIT;
                self.limiter = Limiter::new();
                heard = Heard::TooLoud;
            }
            if self.wait > 0 {
                self.wait -= 1;
                *frame = [0.0; 2];
                continue;
            }
            // Reaches a new volume in about 50 ms, without a click.
            self.gain += (wanted - self.gain) * 0.002;
            self.back += (self.wanted_back - self.back) * 0.002;
            let louder = self.gain * self.back / HUSH;
            *frame = self.limiter.next(frame.map(|part| part * louder));
        }
        heard
    }
}

/// Keeps peaks under [`CEILING`]. It turns down before a peak and lets go slowly
/// after it; nothing is ever cut off.
struct Limiter {
    /// The sound of the last [`AHEAD`] frames, still to come out.
    delay: VecDeque<[f32; 2]>,
    /// The smallest gain any of them needs is in front: (frame, gain), rising.
    needed: VecDeque<(u64, f32)>,
    held: f32,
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
            .is_some_and(|(frame, _)| frame + (AHEAD as u64) <= self.frame)
        {
            self.needed.pop_front();
        }
        let least = self.needed.front().map_or(1.0, |(_, need)| *need);
        // Back up in about 150 ms.
        self.held = (self.held + (1.0 - self.held) * 0.000_14).min(least);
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
        let input = [tone(9_600, 0.3), tone(9_600, 3.0), tone(48_000, 0.3)].concat();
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
        let mut loss = Loss {
            factor: 1.0,
            ..Loss::known()
        };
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
        amplifier.wanted_back = 4.7;
        let mut sound = tone(48_000, 0.9 * HUSH);
        amplifier.run(&mut sound, 1.0, 3.0);
        assert!(peak(&sound) <= CEILING);
        assert!(peak(&sound[40_000..]) > 0.8 * CEILING);
    }

    #[test]
    fn the_mixer_turned_up_by_hand_is_silence_not_a_bang() {
        let mut amplifier = Amplifier::new();
        amplifier.run(&mut tone(48_000, 0.5 * HUSH), 1.0, 3.0);
        let mut sound = tone(PACKET, 0.8);
        assert_eq!(amplifier.run(&mut sound, 1.0, 3.0), Heard::TooLoud);
        assert!(peak(&sound[30..]) == 0.0);
    }

    #[test]
    fn the_start_waits_for_the_app_to_be_turned_down() {
        let mut amplifier = Amplifier::new();
        let mut sound = tone(Amplifier::WAIT, 0.9);
        assert_eq!(amplifier.run(&mut sound, 1.0, 2.0), Heard::Fine);
        assert!(peak(&sound) == 0.0);
    }

    /// Needs speakers and an app that plays: its name is in BOOST_SOURCE.
    #[test]
    #[ignore = "plays sound"]
    fn an_app_is_boosted_and_gets_its_volume_back() {
        let source = std::env::var("BOOST_SOURCE").unwrap_or_default();
        println!("pid {}", std::process::id());
        let booster = Booster::start(&source, 300);
        std::thread::sleep(Duration::from_secs(4));
        assert!(!read_note().is_empty(), "never turned down");
        let since = std::time::Instant::now();
        drop(booster);
        println!("stopped in {} ms", since.elapsed().as_millis());
        assert!(read_note().is_empty(), "the volume was not put back");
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
