//! Minimal Windows VST3 COM host for offline rendering and binary state extraction.

use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::Path;
use std::ptr;

use vst3::Steinberg::Vst::{
    AudioBusBuffers, BusDirections_, Event, Event_, IAudioProcessor, IAudioProcessorTrait,
    IComponent, IComponentTrait, IEditController, IEditControllerTrait, IEventList,
    IEventListTrait, IHostApplication, IHostApplicationTrait, MediaTypes_, NoteOffEvent,
    NoteOnEvent, ProcessContext, ProcessContext_, ProcessData, ProcessModes_, ProcessSetup,
    SpeakerArr, String128, SymbolicSampleSizes_, TChar,
};
use vst3::Steinberg::{
    FUnknown, IBStream, IBStream_, IBStreamTrait, IPluginBaseTrait, IPluginFactory,
    IPluginFactoryTrait, ISizeableStream, ISizeableStreamTrait, PClassInfo, TUID, int32, int64,
    kInvalidArgument, kNotImplemented, kResultFalse, kResultOk, tresult, uint16,
};
use vst3::{Class, ComPtr, ComWrapper, Interface};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryW(lpLibFileName: *const u16) -> *mut c_void;
    fn GetProcAddress(hModule: *mut c_void, lpProcName: *const u8) -> *mut c_void;
    fn FreeLibrary(hLibModule: *mut c_void) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(pvReserved: *mut c_void, dwCoInit: u32) -> i32;
}

#[repr(C)]
struct Win32Msg {
    hwnd: *mut c_void,
    message: u32,
    w_param: usize,
    l_param: isize,
    time: u32,
    pt_x: i32,
    pt_y: i32,
    l_private: u32,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn PeekMessageW(
        lpMsg: *mut Win32Msg,
        hWnd: *mut c_void,
        wMsgFilterMin: u32,
        wMsgFilterMax: u32,
        wRemoveMsg: u32,
    ) -> i32;
    fn TranslateMessage(lpMsg: *const Win32Msg) -> i32;
    fn DispatchMessageW(lpMsg: *const Win32Msg) -> isize;
}

/// Pumps pending Win32 thread messages so JUCE `MessageManager` / `AsyncUpdater` callbacks fire promptly.
pub fn pump_win32_messages() {
    // SAFETY:
    // Required by `PeekMessageW` / `TranslateMessage` / `DispatchMessageW`:
    // - `msg` is a valid aligned `MSG` buffer on the current STA thread.
    // Maintained by:
    // - Zero-initialized `Win32Msg` matching Win64 `MSG` layout; `PM_REMOVE = 1`.
    // Trusted callees: Win32 user32 message queue routines.
    unsafe {
        let mut msg: Win32Msg = std::mem::zeroed();
        for _ in 0..64 {
            if PeekMessageW(&mut msg, ptr::null_mut(), 0, 0, 1) == 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    }
}

/// Errors produced while loading or driving a VST3 plugin in offline mode.
#[derive(Debug)]
pub enum HostError {
    /// Failed to load the `.vst3` dynamic library via `LoadLibraryW`.
    LoadDll(String),
    /// Missing `GetPluginFactory` symbol or null factory pointer.
    MissingFactory,
    /// No `Audio Module Class` processor found in factory.
    MissingProcessorClass,
    /// VST3 COM method failed with `tresult`.
    ComCall(&'static str, tresult),
}

impl std::fmt::Display for HostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LoadDll(p) => write!(f, "failed to load VST3 DLL: {p}"),
            Self::MissingFactory => write!(f, "VST3 DLL missing GetPluginFactory"),
            Self::MissingProcessorClass => write!(f, "VST3 factory has no Audio Module Class"),
            Self::ComCall(step, rc) => write!(f, "VST3 {step} failed with {rc:#x}"),
        }
    }
}

impl std::error::Error for HostError {}

/// In-memory COM stream implementing `IBStream` and `ISizeableStream` for VST3 state I/O.
pub struct MemStream {
    data: RefCell<Vec<u8>>,
    cursor: Cell<usize>,
}

impl Class for MemStream {
    type Interfaces = (IBStream, ISizeableStream);
}

impl MemStream {
    /// Creates an empty writable [`MemStream`].
    pub fn new_empty() -> Self {
        Self {
            data: RefCell::new(Vec::with_capacity(4096)),
            cursor: Cell::new(0),
        }
    }

    /// Creates a readable [`MemStream`] initialized with `bytes`.
    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self {
            data: RefCell::new(bytes),
            cursor: Cell::new(0),
        }
    }

    /// Extracts a clone of the underlying byte buffer.
    pub fn into_bytes(&self) -> Vec<u8> {
        self.data.borrow().clone()
    }
}

impl IBStreamTrait for MemStream {
    unsafe fn read(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_read: *mut int32,
    ) -> tresult {
        if buffer.is_null() || num_bytes < 0 {
            return kInvalidArgument;
        }
        let data = self.data.borrow();
        let pos = self.cursor.get().min(data.len());
        let avail = (data.len() - pos).min(num_bytes as usize);
        if avail > 0 {
            // SAFETY:
            // Required by `ptr::copy_nonoverlapping`:
            // - `data.as_ptr().add(pos)` has `avail` initialized bytes; `buffer` has at least `num_bytes >= avail` writable bytes.
            // Maintained by:
            // - Bounded `avail <= num_bytes` and `pos + avail <= data.len()`; non-null check above.
            // Trusted callees: none.
            unsafe {
                ptr::copy_nonoverlapping(data.as_ptr().add(pos), buffer.cast::<u8>(), avail);
            }
            self.cursor.set(pos + avail);
        }
        if !num_bytes_read.is_null() {
            // SAFETY: `num_bytes_read` checked non-null above.
            unsafe { *num_bytes_read = avail as int32 };
        }
        kResultOk
    }

    unsafe fn write(
        &self,
        buffer: *mut c_void,
        num_bytes: int32,
        num_bytes_written: *mut int32,
    ) -> tresult {
        if buffer.is_null() || num_bytes < 0 {
            return kInvalidArgument;
        }
        let n = num_bytes as usize;
        // SAFETY:
        // Required by `slice::from_raw_parts`:
        // - `buffer` points to `n` initialized bytes supplied by the plugin inside `getState`.
        // Maintained by:
        // - Checked non-null and `num_bytes >= 0` above; VST3 `IBStream::write` contract.
        // Trusted callees: none.
        let src = unsafe { std::slice::from_raw_parts(buffer.cast::<u8>(), n) };
        let mut data = self.data.borrow_mut();
        let pos = self.cursor.get();
        if pos + n > data.len() {
            data.resize(pos + n, 0);
        }
        data[pos..pos + n].copy_from_slice(src);
        self.cursor.set(pos + n);
        if !num_bytes_written.is_null() {
            // SAFETY: `num_bytes_written` checked non-null above.
            unsafe { *num_bytes_written = num_bytes };
        }
        kResultOk
    }

    unsafe fn seek(&self, pos: int64, mode: int32, result: *mut int64) -> tresult {
        let len = self.data.borrow().len() as i64;
        let base = match mode {
            x if x == IBStream_::IStreamSeekMode_::kIBSeekSet => 0i64,
            x if x == IBStream_::IStreamSeekMode_::kIBSeekCur => self.cursor.get() as i64,
            x if x == IBStream_::IStreamSeekMode_::kIBSeekEnd => len,
            _ => return kInvalidArgument,
        };
        let Some(next) = base.checked_add(pos) else {
            return kInvalidArgument;
        };
        if next < 0 {
            return kInvalidArgument;
        }
        self.cursor.set(next as usize);
        if !result.is_null() {
            // SAFETY: `result` checked non-null above.
            unsafe { *result = next };
        }
        kResultOk
    }

    unsafe fn tell(&self, pos: *mut int64) -> tresult {
        if pos.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `pos` checked non-null above.
        unsafe { *pos = self.cursor.get() as int64 };
        kResultOk
    }
}

impl ISizeableStreamTrait for MemStream {
    unsafe fn getStreamSize(&self, size: *mut int64) -> tresult {
        if size.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `size` checked non-null above.
        unsafe { *size = self.data.borrow().len() as int64 };
        kResultOk
    }

    unsafe fn setStreamSize(&self, size: int64) -> tresult {
        if size < 0 {
            return kInvalidArgument;
        }
        self.data.borrow_mut().resize(size as usize, 0);
        kResultOk
    }
}

/// Minimal `IHostApplication` context passed to `IPluginBase::initialize`.
struct HostApp;

impl Class for HostApp {
    type Interfaces = (IHostApplication,);
}

impl IHostApplicationTrait for HostApp {
    unsafe fn getName(&self, name: *mut String128) -> tresult {
        if name.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `name` checked non-null above.
        let dst = unsafe { &mut *name };
        for (i, ch) in "BBCSO-Offline-Host".encode_utf16().enumerate() {
            if i + 1 < dst.len() {
                dst[i] = ch as TChar;
                dst[i + 1] = 0;
            }
        }
        kResultOk
    }

    unsafe fn createInstance(
        &self,
        _cid: *mut TUID,
        _iid: *mut TUID,
        _obj: *mut *mut c_void,
    ) -> tresult {
        kNotImplemented
    }
}

/// Per-block `IEventList` container for sample-accurate MIDI NoteOn/NoteOff events.
struct HostEventList {
    events: RefCell<Vec<Event>>,
}

impl Class for HostEventList {
    type Interfaces = (IEventList,);
}

impl HostEventList {
    fn new() -> Self {
        Self {
            events: RefCell::new(Vec::with_capacity(16)),
        }
    }

    fn clear(&self) {
        self.events.borrow_mut().clear();
    }

    fn push(&self, ev: Event) {
        self.events.borrow_mut().push(ev);
    }
}

impl IEventListTrait for HostEventList {
    unsafe fn getEventCount(&self) -> int32 {
        self.events.borrow().len() as int32
    }

    unsafe fn getEvent(&self, index: int32, e: *mut Event) -> tresult {
        if e.is_null() || index < 0 {
            return kInvalidArgument;
        }
        let list = self.events.borrow();
        let Some(&item) = list.get(index as usize) else {
            return kResultFalse;
        };
        // SAFETY: `e` checked non-null above.
        unsafe { *e = item };
        kResultOk
    }

    unsafe fn addEvent(&self, e: *mut Event) -> tresult {
        if e.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `e` checked non-null above.
        self.events.borrow_mut().push(unsafe { *e });
        kResultOk
    }
}

/// Scheduled MIDI note event relative to render start (in sample frames).
#[derive(Clone, Copy, Debug)]
pub struct ScheduledNote {
    /// Sample frame index relative to render start.
    pub frame: usize,
    /// `true` for NoteOn, `false` for NoteOff.
    pub is_on: bool,
    /// MIDI channel `0..15`.
    pub channel: i16,
    /// MIDI note `0..127`.
    pub pitch: i16,
    /// Normalized velocity `0.0..=1.0`.
    pub velocity: f32,
    /// Unique note identifier for VST3 voice tracking.
    pub note_id: i32,
}

/// Loaded VST3 plugin instance ready for state inspection/mutation and offline audio rendering.
pub struct Vst3HostInstance {
    hmodule: *mut c_void,
    exit_fn: Option<unsafe extern "system" fn() -> bool>,
    _host_ctx: ComWrapper<HostApp>,
    _factory: ComPtr<IPluginFactory>,
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    controller: Option<ComPtr<IEditController>>,
    separate_controller: bool,
    processor_cid: [u8; 16],
    sample_rate: f64,
    block_size: usize,
    num_in_buses: usize,
    num_out_buses: usize,
}

impl Vst3HostInstance {
    /// Loads a `.vst3` binary DLL, initializes its audio processor at `sample_rate`, and activates buses.
    pub fn load(dll_path: &Path, sample_rate: f64, block_size: usize) -> Result<Self, HostError> {
        // Initialize apartment-threaded COM on current thread (idempotent if already initialized)
        // SAFETY: Standard Win32 `CoInitializeEx(null, COINIT_APARTMENTTHREADED = 2)`.
        unsafe {
            let _ = CoInitializeEx(ptr::null_mut(), 2);
        }

        let wide: Vec<u16> = dll_path
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // SAFETY:
        // Required by `LoadLibraryW` / `GetProcAddress`:
        // - `wide` is a NUL-terminated UTF-16 path; symbol names are NUL-terminated ASCII literals.
        // Maintained by:
        // - Explicit `.chain(once(0))` and `b"...\0"` literals.
        // Trusted callees: Win32 loader and target VST3 module entry points.
        let hmodule = unsafe { LoadLibraryW(wide.as_ptr()) };
        if hmodule.is_null() {
            return Err(HostError::LoadDll(dll_path.display().to_string()));
        }

        let init_ptr = unsafe { GetProcAddress(hmodule, c"InitDll".as_ptr().cast::<u8>()) };
        if !init_ptr.is_null() {
            // SAFETY: Standard Windows VST3 `InitDll` signature `extern "system" fn() -> bool`.
            let init_fn: unsafe extern "system" fn() -> bool =
                unsafe { std::mem::transmute(init_ptr) };
            unsafe {
                let _ = init_fn();
            }
        }
        let exit_ptr = unsafe { GetProcAddress(hmodule, c"ExitDll".as_ptr().cast::<u8>()) };
        let exit_fn = if exit_ptr.is_null() {
            None
        } else {
            // SAFETY: Standard Windows VST3 `ExitDll` signature `extern "system" fn() -> bool`.
            Some(unsafe {
                std::mem::transmute::<*mut c_void, unsafe extern "system" fn() -> bool>(exit_ptr)
            })
        };

        let factory_sym =
            unsafe { GetProcAddress(hmodule, c"GetPluginFactory".as_ptr().cast::<u8>()) };
        if factory_sym.is_null() {
            unsafe {
                let _ = FreeLibrary(hmodule);
            }
            return Err(HostError::MissingFactory);
        }
        // SAFETY: Standard VST3 `GetPluginFactory` returns an owned `*mut IPluginFactory` ref.
        let get_factory: unsafe extern "system" fn() -> *mut IPluginFactory =
            unsafe { std::mem::transmute(factory_sym) };
        let raw_factory = unsafe { get_factory() };
        let Some(factory) = (unsafe { ComPtr::from_raw(raw_factory) }) else {
            unsafe {
                let _ = FreeLibrary(hmodule);
            }
            return Err(HostError::MissingFactory);
        };

        // Find the first "Audio Module Class" class entry
        let count = unsafe { factory.countClasses() };
        let mut proc_cid: Option<TUID> = None;
        for idx in 0..count {
            let mut info: PClassInfo = unsafe { std::mem::zeroed() };
            if unsafe { factory.getClassInfo(idx, &mut info) } == kResultOk {
                let cat_bytes: Vec<u8> = info
                    .category
                    .iter()
                    .take_while(|&&c| c != 0)
                    .map(|&c| c as u8)
                    .collect();
                if cat_bytes == b"Audio Module Class" {
                    proc_cid = Some(info.cid);
                    break;
                }
            }
        }
        let Some(cid) = proc_cid else {
            return Err(HostError::MissingProcessorClass);
        };

        let mut raw_comp: *mut c_void = ptr::null_mut();
        let comp_iid = IComponent::IID;
        let rc = unsafe {
            factory.createInstance(
                cid.as_ptr(),
                comp_iid.as_ptr().cast::<i8>(),
                &mut raw_comp,
            )
        };
        if rc != kResultOk || raw_comp.is_null() {
            return Err(HostError::ComCall("createInstance(IComponent)", rc));
        }
        // SAFETY: `createInstance` wrote an owned `IComponent` pointer into `raw_comp`.
        let Some(component) = (unsafe { ComPtr::from_raw(raw_comp.cast::<IComponent>()) }) else {
            return Err(HostError::ComCall("ComPtr(IComponent)", kResultFalse));
        };

        let host_ctx = ComWrapper::new(HostApp);
        let host_unk = host_ctx
            .to_com_ptr::<FUnknown>()
            .ok_or(HostError::ComCall("HostApp::FUnknown", kResultFalse))?;
        let init_rc = unsafe { component.initialize(host_unk.as_ptr()) };
        if init_rc != kResultOk {
            return Err(HostError::ComCall("IComponent::initialize", init_rc));
        }

        let processor = component
            .cast::<IAudioProcessor>()
            .ok_or(HostError::ComCall("cast(IAudioProcessor)", kResultFalse))?;

        // Obtain edit controller (either combined via cast or separate via controller CID)
        let mut separate_controller = false;
        let controller = if let Some(ctrl) = component.cast::<IEditController>() {
            Some(ctrl)
        } else {
            let mut ctrl_cid: TUID = [0; 16];
            if unsafe { component.getControllerClassId(&mut ctrl_cid) } == kResultOk {
                let mut raw_ctrl: *mut c_void = ptr::null_mut();
                let ctrl_iid = IEditController::IID;
                if unsafe {
                    factory.createInstance(
                        ctrl_cid.as_ptr(),
                        ctrl_iid.as_ptr().cast::<i8>(),
                        &mut raw_ctrl,
                    )
                } == kResultOk
                    && !raw_ctrl.is_null()
                {
                    // SAFETY: `createInstance` returned an owned `IEditController`.
                    if let Some(ctrl) =
                        unsafe { ComPtr::from_raw(raw_ctrl.cast::<IEditController>()) }
                    {
                        let _ = unsafe { ctrl.initialize(host_unk.as_ptr()) };
                        separate_controller = true;
                        Some(ctrl)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        };

        let num_in_buses =
            unsafe { component.getBusCount(MediaTypes_::kAudio, BusDirections_::kInput) }.max(0)
                as usize;
        let num_out_buses =
            unsafe { component.getBusCount(MediaTypes_::kAudio, BusDirections_::kOutput) }.max(0)
                as usize;
        let num_ev_in =
            unsafe { component.getBusCount(MediaTypes_::kEvent, BusDirections_::kInput) }.max(0);

        if num_in_buses > 0 && num_out_buses > 0 {
            let mut in_arrs = vec![SpeakerArr::kStereo; num_in_buses];
            let mut out_arrs = vec![SpeakerArr::kStereo; num_out_buses];
            unsafe {
                let _ = processor.setBusArrangements(
                    in_arrs.as_mut_ptr(),
                    num_in_buses as int32,
                    out_arrs.as_mut_ptr(),
                    num_out_buses as int32,
                );
            }
        }

        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kOffline,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32,
            maxSamplesPerBlock: block_size as int32,
            sampleRate: sample_rate,
        };
        let setup_rc = unsafe { processor.setupProcessing(&mut setup) };
        if setup_rc != kResultOk {
            return Err(HostError::ComCall("setupProcessing", setup_rc));
        }

        for b in 0..num_in_buses {
            unsafe {
                let _ = component.activateBus(
                    MediaTypes_::kAudio,
                    BusDirections_::kInput,
                    b as int32,
                    1,
                );
            }
        }
        // Activate main output bus (Bus 0)
        if num_out_buses > 0 {
            unsafe {
                let _ = component.activateBus(
                    MediaTypes_::kAudio,
                    BusDirections_::kOutput,
                    0,
                    1,
                );
            }
        }
        for b in 0..num_ev_in {
            unsafe {
                let _ = component.activateBus(MediaTypes_::kEvent, BusDirections_::kInput, b, 1);
            }
        }

        unsafe {
            let _ = component.setActive(1);
            let _ = processor.setProcessing(1);
        }

        let mut processor_cid = [0u8; 16];
        for (dst, &src) in processor_cid.iter_mut().zip(cid.iter()) {
            *dst = src as u8;
        }

        Ok(Self {
            hmodule,
            exit_fn,
            _host_ctx: host_ctx,
            _factory: factory,
            component,
            processor,
            controller,
            separate_controller,
            processor_cid,
            sample_rate,
            block_size,
            num_in_buses,
            num_out_buses,
        })
    }

    /// Returns the 16-byte VST3 processor class UID (`FUID` in Windows COM byte order).
    #[inline(always)]
    pub const fn processor_cid(&self) -> [u8; 16] {
        self.processor_cid
    }

    /// Queries `IAudioProcessor::getLatencySamples()`.
    pub fn latency_samples(&self) -> u32 {
        // SAFETY: `self.processor` is an initialized, active `IAudioProcessor`.
        unsafe { self.processor.getLatencySamples() }
    }

    /// Resets plugin voice and DSP buffers (`setProcessing(0)` -> `setActive(0)` -> `setActive(1)` -> `setProcessing(1)`).
    pub fn reset_audio(&self) {
        // SAFETY: Valid active VST3 `IComponent` and `IAudioProcessor` pointers.
        unsafe {
            let _ = self.processor.setProcessing(0);
            let _ = self.component.setActive(0);
            let _ = self.component.setActive(1);
            let _ = self.processor.setProcessing(1);
        }
    }

    /// Reads the raw `IComponent::getState` bytes.
    pub fn get_component_state(&self) -> Result<Vec<u8>, HostError> {
        let stream = ComWrapper::new(MemStream::new_empty());
        let ibs = stream
            .to_com_ptr::<IBStream>()
            .ok_or(HostError::ComCall("MemStream::IBStream", kResultFalse))?;
        let rc = unsafe { self.component.getState(ibs.as_ptr()) };
        if rc != kResultOk {
            return Err(HostError::ComCall("IComponent::getState", rc));
        }
        Ok(stream.into_bytes())
    }

    /// Reads the raw `IEditController::getState` bytes (empty if controller writes nothing).
    pub fn get_controller_state(&self) -> Vec<u8> {
        let Some(ctrl) = &self.controller else {
            return Vec::new();
        };
        let stream = ComWrapper::new(MemStream::new_empty());
        let Some(ibs) = stream.to_com_ptr::<IBStream>() else {
            return Vec::new();
        };
        let rc = unsafe { ctrl.getState(ibs.as_ptr()) };
        if rc == kResultOk {
            stream.into_bytes()
        } else {
            Vec::new()
        }
    }

    /// Applies `bytes` via `IComponent::setState` (and `IEditController::setComponentState` if present).
    pub fn set_component_state(&self, bytes: &[u8]) -> Result<(), HostError> {
        let stream = ComWrapper::new(MemStream::from_bytes(bytes.to_vec()));
        let ibs = stream
            .to_com_ptr::<IBStream>()
            .ok_or(HostError::ComCall("MemStream::IBStream", kResultFalse))?;
        let rc = unsafe { self.component.setState(ibs.as_ptr()) };
        if rc != kResultOk {
            return Err(HostError::ComCall("IComponent::setState", rc));
        }
        if let Some(ctrl) = &self.controller {
            let s2 = ComWrapper::new(MemStream::from_bytes(bytes.to_vec()));
            if let Some(ibs2) = s2.to_com_ptr::<IBStream>() {
                unsafe {
                    let _ = ctrl.setComponentState(ibs2.as_ptr());
                }
            }
        }
        Ok(())
    }

    /// Renders `total_frames` of offline stereo audio, returning mono-summed `(L + R) * 0.5` samples
    /// from Output Bus 0. Optionally feeds `input_audio` into Input Bus 0 (for effect testing).
    pub fn render_offline(
        &self,
        total_frames: usize,
        notes: &[ScheduledNote],
        input_audio: Option<&[f32]>,
    ) -> Result<Vec<f32>, HostError> {
        let mut out_mono = Vec::with_capacity(total_frames);
        let blk = self.block_size;

        // Allocate scratch buffers for all input and output stereo buses
        let in_bus_count = self.num_in_buses;
        let out_bus_count = self.num_out_buses.max(1);
        let mut in_storage = vec![0.0f32; in_bus_count * 2 * blk];
        let mut out_storage = vec![0.0f32; out_bus_count * 2 * blk];

        let ev_list = ComWrapper::new(HostEventList::new());
        let ev_ptr = ev_list
            .to_com_ptr::<IEventList>()
            .ok_or(HostError::ComCall("HostEventList::IEventList", kResultFalse))?;

        let mut frame_cursor = 0usize;
        while frame_cursor < total_frames {
            let n = (total_frames - frame_cursor).min(blk);
            in_storage.fill(0.0);
            out_storage.fill(0.0);

            if let Some(src) = input_audio
                && in_bus_count > 0
            {
                for i in 0..n {
                    let v = src.get(frame_cursor + i).copied().unwrap_or(0.0);
                    in_storage[i] = v;
                    in_storage[blk + i] = v;
                }
            }

            ev_list.clear();
            for sn in notes {
                if sn.frame >= frame_cursor && sn.frame < frame_cursor + n {
                    let offset = (sn.frame - frame_cursor) as int32;
                    let ev = if sn.is_on {
                        let mut e: Event = unsafe { std::mem::zeroed() };
                        e.busIndex = 0;
                        e.sampleOffset = offset;
                        e.ppqPosition = (sn.frame as f64) / (self.sample_rate * 0.5);
                        e.flags = Event_::EventFlags_::kIsLive as uint16;
                        e.r#type = Event_::EventTypes_::kNoteOnEvent as uint16;
                        e.__field0.noteOn = NoteOnEvent {
                            channel: sn.channel,
                            pitch: sn.pitch,
                            tuning: 0.0,
                            velocity: sn.velocity,
                            length: 0,
                            noteId: sn.note_id,
                        };
                        e
                    } else {
                        let mut e: Event = unsafe { std::mem::zeroed() };
                        e.busIndex = 0;
                        e.sampleOffset = offset;
                        e.ppqPosition = (sn.frame as f64) / (self.sample_rate * 0.5);
                        e.flags = Event_::EventFlags_::kIsLive as uint16;
                        e.r#type = Event_::EventTypes_::kNoteOffEvent as uint16;
                        e.__field0.noteOff = NoteOffEvent {
                            channel: sn.channel,
                            pitch: sn.pitch,
                            velocity: sn.velocity,
                            noteId: sn.note_id,
                            tuning: 0.0,
                        };
                        e
                    };
                    ev_list.push(ev);
                }
            }

            let mut in_chan_ptrs: Vec<*mut f32> = Vec::with_capacity(in_bus_count * 2);
            for b in 0..in_bus_count {
                // SAFETY: `in_storage` has `in_bus_count * 2 * blk` valid `f32` elements.
                unsafe {
                    let base = in_storage.as_mut_ptr().add(b * 2 * blk);
                    in_chan_ptrs.push(base);
                    in_chan_ptrs.push(base.add(blk));
                }
            }

            let mut out_chan_ptrs: Vec<*mut f32> = Vec::with_capacity(out_bus_count * 2);
            for b in 0..out_bus_count {
                // SAFETY: `out_storage` has `out_bus_count * 2 * blk` valid `f32` elements.
                unsafe {
                    let base = out_storage.as_mut_ptr().add(b * 2 * blk);
                    out_chan_ptrs.push(base);
                    out_chan_ptrs.push(base.add(blk));
                }
            }

            let mut in_buses: Vec<AudioBusBuffers> = (0..in_bus_count)
                .map(|b| {
                    let mut bus: AudioBusBuffers = unsafe { std::mem::zeroed() };
                    bus.numChannels = 2;
                    bus.__field0.channelBuffers32 = unsafe { in_chan_ptrs.as_mut_ptr().add(b * 2) };
                    bus
                })
                .collect();

            let mut out_buses: Vec<AudioBusBuffers> = (0..out_bus_count)
                .map(|b| {
                    let mut bus: AudioBusBuffers = unsafe { std::mem::zeroed() };
                    bus.numChannels = 2;
                    bus.__field0.channelBuffers32 =
                        unsafe { out_chan_ptrs.as_mut_ptr().add(b * 2) };
                    bus
                })
                .collect();

            let mut ctx: ProcessContext = unsafe { std::mem::zeroed() };
            ctx.state = (ProcessContext_::StatesAndFlags_::kPlaying
                | ProcessContext_::StatesAndFlags_::kTempoValid
                | ProcessContext_::StatesAndFlags_::kTimeSigValid) as u32;
            ctx.sampleRate = self.sample_rate;
            ctx.projectTimeSamples = frame_cursor as int64;
            ctx.tempo = 120.0;
            ctx.timeSigNumerator = 4;
            ctx.timeSigDenominator = 4;

            let mut pd = ProcessData {
                processMode: ProcessModes_::kOffline,
                symbolicSampleSize: SymbolicSampleSizes_::kSample32,
                numSamples: n as int32,
                numInputs: in_bus_count as int32,
                numOutputs: self.num_out_buses as int32,
                inputs: if in_bus_count > 0 {
                    in_buses.as_mut_ptr()
                } else {
                    ptr::null_mut()
                },
                outputs: if self.num_out_buses > 0 {
                    out_buses.as_mut_ptr()
                } else {
                    ptr::null_mut()
                },
                inputParameterChanges: ptr::null_mut(),
                outputParameterChanges: ptr::null_mut(),
                inputEvents: ev_ptr.as_ptr(),
                outputEvents: ptr::null_mut(),
                processContext: &mut ctx,
            };

            let rc = unsafe { self.processor.process(&mut pd) };
            if rc != kResultOk {
                return Err(HostError::ComCall("IAudioProcessor::process", rc));
            }

            // Read Bus 0 stereo output
            for i in 0..n {
                let l = out_storage[i];
                let r = out_storage[blk + i];
                out_mono.push((l + r) * 0.5);
            }

            frame_cursor += n;
        }

        Ok(out_mono)
    }
}

impl Drop for Vst3HostInstance {
    fn drop(&mut self) {
        // SAFETY: Orderly VST3 teardown (`setProcessing(0)` -> `setActive(0)` -> `terminate` -> `ExitDll` -> `FreeLibrary`).
        unsafe {
            let _ = self.processor.setProcessing(0);
            let _ = self.component.setActive(0);
            if self.separate_controller
                && let Some(ctrl) = &self.controller
            {
                let _ = ctrl.terminate();
            }
            let _ = self.component.terminate();
        }
        // Note: `ComPtr` fields drop after `Drop::drop`! Wait — if we call `FreeLibrary` inside `Drop::drop`
        // BEFORE fields (`_factory`, `component`, `processor`, `controller`) drop, their `release()` calls
        // would jump into an unloaded DLL! Therefore we do NOT call `FreeLibrary` before field drop:
        // instead we wrap DLL handle in a trailing struct field if unloading is desired, or keep module loaded
        // for process lifetime (standard practice for JUCE VST3 plugins whose background threads/TLS outlive instances).
        let _ = (self.hmodule, self.exit_fn);
    }
}

use std::os::windows::ffi::OsStrExt;
