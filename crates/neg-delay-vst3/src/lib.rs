//! VST3 negative-delay and channel-volume effect plugin (`BBCSO NegDelay`).
//!
//! Exposes a fixed `500.0 ms` PDC ceiling to FL Studio / Patcher while delaying audio by
//! `(500.0 - neg_delay_ms)` in [`dsp::StereoDelayLine`], allowing parallel branches inside Patcher
//! to pull sample attacks backward onto the beat grid with zero PDC graph restarts.

pub mod dsp;

use std::cell::Cell;
use std::ffi::{CString, c_char, c_void};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::{ptr, slice};

use vst3::Steinberg::Vst::{
    AudioBusBuffers, BusDirection, BusDirections, BusDirections_, BusInfo, BusInfo_, BusType,
    BusTypes_, IAudioProcessor, IAudioProcessorTrait, IComponent, IComponentHandler,
    IComponentTrait, IEditController, IEditControllerTrait, IParamValueQueueTrait,
    IParameterChangesTrait, IProcessContextRequirements, IProcessContextRequirementsTrait, IoMode,
    MediaType, MediaTypes, MediaTypes_, ParameterInfo, ParameterInfo_, ProcessData, ProcessSetup,
    RoutingInfo, SpeakerArr, SpeakerArrangement, String128, SymbolicSampleSizes,
    SymbolicSampleSizes_, TChar,
};
use vst3::Steinberg::{
    FIDString, FUnknown, IBStream, IBStreamTrait, IPlugView, IPluginBaseTrait, IPluginFactory,
    IPluginFactory2, IPluginFactory2Trait, IPluginFactoryTrait, PClassInfo, PClassInfo_,
    PClassInfo2, PFactoryInfo, PFactoryInfo_, TBool, TUID, int32, kInvalidArgument,
    kNotImplemented, kResultFalse, kResultOk, kResultTrue, tresult, uint32,
};
use vst3::{Class, ComPtr, ComRef, ComWrapper, uid};

use crate::dsp::{
    DEFAULT_VOLUME_NORM, MAX_NEG_DELAY_MS, Param, PluginState, STATE_WIRE_LEN, StereoDelayLine,
    latency_samples_for_rate,
};

/// Human-readable VST3 plugin name shown in FL Studio and Patcher.
pub const PLUGIN_NAME: &str = "BBCSO NegDelay";

/// Plugin vendor string stored in VST3 factory metadata and Fruity Wrapper chunks.
pub const PLUGIN_VENDOR: &str = "OrchestralToolsRS";

/// Unique 16-byte VST3 processor class UID (`FUID`).
pub const PROCESSOR_CID: TUID = uid(0x8A4F19C2, 0x3D714B8E, 0x9F23C4A1, 0x56E07B19);

/// Unique 16-byte VST3 edit controller class UID (`FUID`).
pub const CONTROLLER_CID: TUID = uid(0x8A4F19C3, 0x3D714B8E, 0x9F23C4A1, 0x56E07B20);

/// Copies a UTF-8 `&str` into a fixed-size NUL-terminated C `char` buffer.
fn copy_cstring(src: &str, dst: &mut [c_char]) {
    if dst.is_empty() {
        return;
    }
    let clean = CString::new(src).unwrap_or_default();
    let bytes = clean.as_bytes_with_nul();
    let count = bytes.len().min(dst.len());
    for i in 0..count {
        dst[i] = bytes[i] as c_char;
    }
    dst[dst.len() - 1] = 0;
}

/// Copies a UTF-8 `&str` into a fixed-size NUL-terminated UTF-16 `TChar` buffer.
fn copy_wstring(src: &str, dst: &mut [TChar]) {
    if dst.is_empty() {
        return;
    }
    let mut written = 0usize;
    for (ch, slot) in src.encode_utf16().zip(dst.iter_mut()) {
        *slot = ch as TChar;
        written += 1;
    }
    if written < dst.len() {
        dst[written] = 0;
    } else {
        dst[dst.len() - 1] = 0;
    }
}

/// Reads an exact byte slice from a raw VST3 `IBStream` pointer.
///
/// # Safety
/// - `stream` must be either null or a valid COM pointer implementing `IBStream` for the call duration.
unsafe fn read_ibstream(stream: *mut IBStream) -> Option<[u8; STATE_WIRE_LEN]> {
    // SAFETY:
    // Required by `ComRef::from_raw`:
    // - `stream` is null or a valid live `IBStream` interface pointer supplied by the VST3 host.
    // Maintained by:
    // - Only called synchronously inside `setState` / `setComponentState` before returning to host.
    // Trusted callees:
    // - `ComRef::from_raw` checks for null before constructing the reference.
    let s = unsafe { ComRef::from_raw(stream) }?;
    let mut buf = [0u8; STATE_WIRE_LEN];
    let mut num_read: int32 = 0;
    // SAFETY:
    // Required by `IBStream::read`:
    // - `buf.as_mut_ptr()` points to `STATE_WIRE_LEN` writable bytes; `&mut num_read` is valid.
    // Maintained by:
    // - Stack-allocated `buf` and `num_read` outlive the call.
    // Trusted callees:
    // - Host-provided `IBStream` COM vtable adheres to Steinberg VST3 ABI.
    let res = unsafe {
        s.read(
            buf.as_mut_ptr().cast::<c_void>(),
            STATE_WIRE_LEN as int32,
            &mut num_read,
        )
    };
    if res == kResultOk && (num_read as usize) == STATE_WIRE_LEN {
        Some(buf)
    } else {
        None
    }
}

/// Writes a byte slice to a raw VST3 `IBStream` pointer.
///
/// # Safety
/// - `stream` must be either null or a valid COM pointer implementing `IBStream` for the call duration.
unsafe fn write_ibstream(stream: *mut IBStream, data: &[u8; STATE_WIRE_LEN]) -> tresult {
    // SAFETY:
    // Required by `ComRef::from_raw`:
    // - `stream` is null or a valid live `IBStream` interface pointer supplied by the VST3 host.
    // Maintained by:
    // - Called synchronously inside `getState`.
    // Trusted callees:
    // - `ComRef::from_raw` handles null safely.
    let Some(s) = (unsafe { ComRef::from_raw(stream) }) else {
        return kInvalidArgument;
    };
    let mut num_written: int32 = 0;
    // SAFETY:
    // Required by `IBStream::write`:
    // - `data.as_ptr()` points to `STATE_WIRE_LEN` readable bytes; `&mut num_written` is valid.
    // Maintained by:
    // - Borrowed `data` and stack `num_written` outlive the call.
    // Trusted callees:
    // - Host-provided `IBStream` COM vtable adheres to Steinberg VST3 ABI.
    let res = unsafe {
        s.write(
            data.as_ptr().cast::<c_void>().cast_mut(),
            STATE_WIRE_LEN as int32,
            &mut num_written,
        )
    };
    if res == kResultOk && (num_written as usize) == STATE_WIRE_LEN {
        kResultOk
    } else {
        kResultFalse
    }
}

/// VST3 audio processor component implementing negative delay via fixed PDC + ring buffer.
struct NegDelayProcessor {
    neg_delay_norm: AtomicU64,
    volume_norm: AtomicU64,
    sample_rate: AtomicU64,
    delay_line: Mutex<StereoDelayLine>,
}

impl Class for NegDelayProcessor {
    type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements);
}

impl NegDelayProcessor {
    fn new() -> Self {
        let initial_sr = 48_000.0f64;
        Self {
            neg_delay_norm: AtomicU64::new(0.0f64.to_bits()),
            volume_norm: AtomicU64::new(DEFAULT_VOLUME_NORM.to_bits()),
            sample_rate: AtomicU64::new(initial_sr.to_bits()),
            delay_line: Mutex::new(StereoDelayLine::new(initial_sr)),
        }
    }

    #[inline(always)]
    fn load_state(&self) -> PluginState {
        PluginState::new(
            f64::from_bits(self.neg_delay_norm.load(Ordering::Relaxed)),
            f64::from_bits(self.volume_norm.load(Ordering::Relaxed)),
        )
    }

    #[inline(always)]
    fn store_state(&self, st: PluginState) {
        self.neg_delay_norm
            .store(st.neg_delay_norm().to_bits(), Ordering::Relaxed);
        self.volume_norm
            .store(st.volume_norm().to_bits(), Ordering::Relaxed);
    }
}

impl IPluginBaseTrait for NegDelayProcessor {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IComponentTrait for NegDelayProcessor {
    unsafe fn getControllerClassId(&self, class_id: *mut TUID) -> tresult {
        if class_id.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `*class_id = ...`:
        // - `class_id` is non-null, aligned, and points to writable `TUID` provided by host.
        // Maintained by:
        // - Explicit null check above; VST3 ABI guarantees valid out-pointer.
        // Trusted callees: none.
        unsafe { *class_id = CONTROLLER_CID };
        kResultOk
    }

    unsafe fn setIoMode(&self, _mode: IoMode) -> tresult {
        kResultOk
    }

    unsafe fn getBusCount(&self, media_type: MediaType, dir: BusDirection) -> i32 {
        match media_type as MediaTypes {
            MediaTypes_::kAudio => match dir as BusDirections {
                BusDirections_::kInput | BusDirections_::kOutput => 1,
                _ => 0,
            },
            _ => 0,
        }
    }

    unsafe fn getBusInfo(
        &self,
        media_type: MediaType,
        dir: BusDirection,
        index: i32,
        bus: *mut BusInfo,
    ) -> tresult {
        if bus.is_null() || index != 0 || (media_type as MediaTypes) != MediaTypes_::kAudio {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `&mut *bus`:
        // - `bus` is non-null and points to a valid `BusInfo` struct allocated by the host.
        // Maintained by:
        // - Explicit null check above; VST3 `IComponent::getBusInfo` contract.
        // Trusted callees: none.
        let bus = unsafe { &mut *bus };
        bus.mediaType = MediaTypes_::kAudio as MediaType;
        bus.channelCount = 2;
        bus.busType = BusTypes_::kMain as BusType;
        bus.flags = BusInfo_::BusFlags_::kDefaultActive as uint32;
        match dir as BusDirections {
            BusDirections_::kInput => {
                bus.direction = BusDirections_::kInput as BusDirection;
                copy_wstring("Stereo In", &mut bus.name);
                kResultOk
            }
            BusDirections_::kOutput => {
                bus.direction = BusDirections_::kOutput as BusDirection;
                copy_wstring("Stereo Out", &mut bus.name);
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn getRoutingInfo(
        &self,
        _in_info: *mut RoutingInfo,
        _out_info: *mut RoutingInfo,
    ) -> tresult {
        kNotImplemented
    }

    unsafe fn activateBus(
        &self,
        _media_type: MediaType,
        _dir: BusDirection,
        _index: i32,
        _state: TBool,
    ) -> tresult {
        kResultOk
    }

    unsafe fn setActive(&self, state: TBool) -> tresult {
        if state != 0
            && let Ok(mut dl) = self.delay_line.lock()
        {
            dl.clear();
        }
        kResultOk
    }

    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        // SAFETY:
        // Required by `read_ibstream`:
        // - `state` is the host-supplied `IBStream` pointer for this call.
        // Maintained by:
        // - Synchronous call within `IComponent::setState`.
        // Trusted callees: `read_ibstream`.
        if let Some(raw) = unsafe { read_ibstream(state) }
            && let Some(parsed) = PluginState::from_wire(&raw)
        {
            self.store_state(parsed);
            return kResultOk;
        }
        kResultFalse
    }

    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let wire = self.load_state().to_wire();
        // SAFETY:
        // Required by `write_ibstream`:
        // - `state` is the host-supplied `IBStream` pointer for this call.
        // Maintained by:
        // - Synchronous call within `IComponent::getState`.
        // Trusted callees: `write_ibstream`.
        unsafe { write_ibstream(state, &wire) }
    }
}

impl IAudioProcessorTrait for NegDelayProcessor {
    unsafe fn setBusArrangements(
        &self,
        inputs: *mut SpeakerArrangement,
        num_ins: i32,
        outputs: *mut SpeakerArrangement,
        num_outs: i32,
    ) -> tresult {
        if num_ins != 1 || num_outs != 1 || inputs.is_null() || outputs.is_null() {
            return kResultFalse;
        }
        // SAFETY:
        // Required by `*inputs` / `*outputs`:
        // - Both pointers are non-null and point to at least 1 `SpeakerArrangement`.
        // Maintained by:
        // - Checked `num_ins == 1`, `num_outs == 1`, and non-null above.
        // Trusted callees: none.
        let (in_arr, out_arr) = unsafe { (*inputs, *outputs) };
        if in_arr == SpeakerArr::kStereo && out_arr == SpeakerArr::kStereo {
            kResultTrue
        } else {
            kResultFalse
        }
    }

    unsafe fn getBusArrangement(
        &self,
        dir: BusDirection,
        index: i32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if arr.is_null() || index != 0 {
            return kInvalidArgument;
        }
        match dir as BusDirections {
            BusDirections_::kInput | BusDirections_::kOutput => {
                // SAFETY:
                // Required by `*arr = ...`:
                // - `arr` is non-null and points to writable `SpeakerArrangement`.
                // Maintained by:
                // - Explicit null check above.
                // Trusted callees: none.
                unsafe { *arr = SpeakerArr::kStereo };
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn canProcessSampleSize(&self, symbolic_sample_size: i32) -> tresult {
        match symbolic_sample_size as SymbolicSampleSizes {
            SymbolicSampleSizes_::kSample32 => kResultOk,
            _ => kNotImplemented,
        }
    }

    unsafe fn getLatencySamples(&self) -> u32 {
        let sr = f64::from_bits(self.sample_rate.load(Ordering::Relaxed));
        latency_samples_for_rate(sr)
    }

    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        if setup.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `(*setup).sampleRate`:
        // - `setup` is non-null and points to a valid `ProcessSetup` from the host.
        // Maintained by:
        // - Explicit null check above.
        // Trusted callees: none.
        let sr = unsafe { (*setup).sampleRate };
        self.sample_rate.store(sr.to_bits(), Ordering::Relaxed);
        if let Ok(mut dl) = self.delay_line.lock() {
            dl.configure(sr);
        }
        kResultOk
    }

    unsafe fn setProcessing(&self, _state: TBool) -> tresult {
        kResultOk
    }

    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        if data.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `&*data`:
        // - `data` is non-null and valid for the duration of `IAudioProcessor::process`.
        // Maintained by:
        // - Checked non-null above; VST3 host audio thread contract.
        // Trusted callees: none.
        let pd = unsafe { &*data };

        // Apply incoming parameter automation points
        // SAFETY:
        // Required by `ComRef::from_raw`:
        // - `pd.inputParameterChanges` is either null or a valid `IParameterChanges` COM pointer.
        // Maintained by:
        // - VST3 `ProcessData` invariant during `process()`.
        // Trusted callees: Host `IParameterChanges` / `IParamValueQueue` vtables.
        if let Some(changes) = unsafe { ComRef::from_raw(pd.inputParameterChanges) } {
            let count = unsafe { changes.getParameterCount() };
            for idx in 0..count {
                if let Some(queue) = unsafe { ComRef::from_raw(changes.getParameterData(idx)) } {
                    let pid = unsafe { queue.getParameterId() };
                    let pts = unsafe { queue.getPointCount() };
                    if pts > 0 {
                        let mut offset: int32 = 0;
                        let mut val: f64 = 0.0;
                        if unsafe { queue.getPoint(pts - 1, &mut offset, &mut val) } == kResultTrue
                        {
                            let clamped = val.clamp(0.0, 1.0);
                            match Param::from_raw(pid) {
                                Some(Param::NegDelay) => {
                                    self.neg_delay_norm
                                        .store(clamped.to_bits(), Ordering::Relaxed);
                                }
                                Some(Param::Volume) => {
                                    self.volume_norm.store(clamped.to_bits(), Ordering::Relaxed);
                                }
                                None => {}
                            }
                        }
                    }
                }
            }
        }

        let num_samples = pd.numSamples.max(0) as usize;
        if num_samples == 0 || pd.numInputs < 1 || pd.numOutputs < 1 {
            return kResultOk;
        }
        if pd.inputs.is_null() || pd.outputs.is_null() {
            return kResultOk;
        }

        // SAFETY:
        // Required by `&*pd.inputs` and `&*pd.outputs`:
        // - `pd.inputs` and `pd.outputs` are non-null with at least 1 `AudioBusBuffers`.
        // Maintained by:
        // - Checked `numInputs >= 1`, `numOutputs >= 1`, and non-null pointers above.
        // Trusted callees: none.
        let in_bus: &AudioBusBuffers = unsafe { &*pd.inputs };
        let out_bus: &AudioBusBuffers = unsafe { &*pd.outputs };
        if in_bus.numChannels < 2 || out_bus.numChannels < 2 {
            return kResultOk;
        }

        // SAFETY:
        // Required by channel pointer dereferences and `slice::from_raw_parts(_mut)`:
        // - `channelBuffers32` contains at least 2 valid `f32` channel pointers of `num_samples` length.
        // - Input and output slices may alias in VST3 in-place processing; therefore we copy input
        //   samples per frame or copy into stack/scratch if aliasing occurs.
        // Maintained by:
        // - `canProcessSampleSize` only accepts `kSample32`; checked `numChannels >= 2` and `num_samples > 0`.
        // - Below we check pointer equality and handle in-place buffers without aliasing `&[f32]` and `&mut [f32]`.
        // Trusted callees: `StereoDelayLine::process_f32`.
        unsafe {
            let in_chans = slice::from_raw_parts(in_bus.__field0.channelBuffers32, 2);
            let out_chans = slice::from_raw_parts(out_bus.__field0.channelBuffers32, 2);
            if in_chans[0].is_null()
                || in_chans[1].is_null()
                || out_chans[0].is_null()
                || out_chans[1].is_null()
            {
                return kResultOk;
            }

            let state = self.load_state();
            let in_place = ptr::eq(in_chans[0], out_chans[0])
                || ptr::eq(in_chans[1], out_chans[1])
                || ptr::eq(in_chans[0], out_chans[1])
                || ptr::eq(in_chans[1], out_chans[0]);

            if let Ok(mut dl) = self.delay_line.try_lock() {
                if in_place {
                    // Process in small 256-frame stack chunks so `&[f32]` and `&mut [f32]` never alias!
                    let mut tmp_l = [0.0f32; 256];
                    let mut tmp_r = [0.0f32; 256];
                    let mut offset = 0usize;
                    while offset < num_samples {
                        let chunk = (num_samples - offset).min(256);
                        ptr::copy_nonoverlapping(in_chans[0].add(offset), tmp_l.as_mut_ptr(), chunk);
                        ptr::copy_nonoverlapping(in_chans[1].add(offset), tmp_r.as_mut_ptr(), chunk);
                        let out_l = slice::from_raw_parts_mut(out_chans[0].add(offset), chunk);
                        let out_r = slice::from_raw_parts_mut(out_chans[1].add(offset), chunk);
                        dl.process_f32(&tmp_l[..chunk], &tmp_r[..chunk], out_l, out_r, state);
                        offset += chunk;
                    }
                } else {
                    let in_l = slice::from_raw_parts(in_chans[0], num_samples);
                    let in_r = slice::from_raw_parts(in_chans[1], num_samples);
                    let out_l = slice::from_raw_parts_mut(out_chans[0], num_samples);
                    let out_r = slice::from_raw_parts_mut(out_chans[1], num_samples);
                    dl.process_f32(in_l, in_r, out_l, out_r, state);
                }
            }
        }

        kResultOk
    }

    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
}

impl IProcessContextRequirementsTrait for NegDelayProcessor {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        0
    }
}

/// VST3 edit controller exposing `Negative Delay` (`0..500 ms`) and `Volume` (`0..125%`).
struct NegDelayController {
    neg_delay_norm: Cell<f64>,
    volume_norm: Cell<f64>,
}

impl Class for NegDelayController {
    type Interfaces = (IEditController,);
}

impl NegDelayController {
    fn new() -> Self {
        Self {
            neg_delay_norm: Cell::new(0.0),
            volume_norm: Cell::new(DEFAULT_VOLUME_NORM),
        }
    }
}

impl IPluginBaseTrait for NegDelayController {
    unsafe fn initialize(&self, _context: *mut FUnknown) -> tresult {
        kResultOk
    }

    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IEditControllerTrait for NegDelayController {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        // SAFETY:
        // Required by `read_ibstream`:
        // - `state` is the host-supplied `IBStream` pointer for this call.
        // Maintained by:
        // - Synchronous call inside `IEditController::setComponentState`.
        // Trusted callees: `read_ibstream`.
        if let Some(raw) = unsafe { read_ibstream(state) }
            && let Some(parsed) = PluginState::from_wire(&raw)
        {
            self.neg_delay_norm.set(parsed.neg_delay_norm());
            self.volume_norm.set(parsed.volume_norm());
            return kResultOk;
        }
        kResultOk
    }

    unsafe fn setState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getState(&self, _state: *mut IBStream) -> tresult {
        kResultOk
    }

    unsafe fn getParameterCount(&self) -> i32 {
        2
    }

    unsafe fn getParameterInfo(&self, param_index: i32, info: *mut ParameterInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `&mut *info`:
        // - `info` is non-null and points to writable `ParameterInfo`.
        // Maintained by:
        // - Explicit null check above.
        // Trusted callees: none.
        let info = unsafe { &mut *info };
        match param_index {
            0 => {
                info.id = Param::NegDelay.raw();
                copy_wstring("Negative Delay", &mut info.title);
                copy_wstring("NegDly", &mut info.shortTitle);
                copy_wstring("ms", &mut info.units);
                info.stepCount = 0;
                info.defaultNormalizedValue = 0.0;
                info.unitId = 0;
                info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate;
                kResultOk
            }
            1 => {
                info.id = Param::Volume.raw();
                copy_wstring("Volume", &mut info.title);
                copy_wstring("Vol", &mut info.shortTitle);
                copy_wstring("%", &mut info.units);
                info.stepCount = 0;
                info.defaultNormalizedValue = DEFAULT_VOLUME_NORM;
                info.unitId = 0;
                info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate;
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn getParamStringByValue(
        &self,
        id: u32,
        value_normalized: f64,
        string: *mut String128,
    ) -> tresult {
        if string.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `&mut *string`:
        // - `string` is non-null and points to writable `String128` (`[TChar; 128]`).
        // Maintained by:
        // - Explicit null check above.
        // Trusted callees: none.
        let dst = unsafe { &mut *string };
        let v = value_normalized.clamp(0.0, 1.0);
        match Param::from_raw(id) {
            Some(Param::NegDelay) => {
                let ms = v * MAX_NEG_DELAY_MS;
                let text = if ms < 0.05 {
                    "0.0".to_string()
                } else {
                    format!("-{ms:.1}")
                };
                copy_wstring(&text, dst);
                kResultOk
            }
            Some(Param::Volume) => {
                let pct = (v / DEFAULT_VOLUME_NORM) * 100.0;
                copy_wstring(&format!("{pct:.1}"), dst);
                kResultOk
            }
            None => kInvalidArgument,
        }
    }

    unsafe fn getParamValueByString(
        &self,
        id: u32,
        string: *mut TChar,
        value_normalized: *mut f64,
    ) -> tresult {
        if string.is_null() || value_normalized.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by UTF-16 scan and `*value_normalized = ...`:
        // - `string` is a NUL-terminated UTF-16 string bounded to 128 chars; `value_normalized` is valid.
        // Maintained by:
        // - Explicit null checks and bounded 128-code-unit scan.
        // Trusted callees: none.
        let parsed = unsafe {
            let mut len = 0usize;
            while len < 128 && *string.add(len) != 0 {
                len += 1;
            }
            let units = slice::from_raw_parts(string.cast::<u16>(), len);
            String::from_utf16(units).ok().and_then(|s| {
                s.trim()
                    .trim_end_matches("ms")
                    .trim_end_matches('%')
                    .trim()
                    .parse::<f64>()
                    .ok()
            })
        };
        let Some(raw_num) = parsed else {
            return kInvalidArgument;
        };
        let norm = match Param::from_raw(id) {
            Some(Param::NegDelay) => (raw_num.abs() / MAX_NEG_DELAY_MS).clamp(0.0, 1.0),
            Some(Param::Volume) => ((raw_num / 100.0) * DEFAULT_VOLUME_NORM).clamp(0.0, 1.0),
            None => return kInvalidArgument,
        };
        // SAFETY: `value_normalized` checked non-null above.
        unsafe { *value_normalized = norm };
        kResultOk
    }

    unsafe fn normalizedParamToPlain(&self, id: u32, value_normalized: f64) -> f64 {
        let v = value_normalized.clamp(0.0, 1.0);
        match Param::from_raw(id) {
            Some(Param::NegDelay) => -(v * MAX_NEG_DELAY_MS),
            Some(Param::Volume) => (v / DEFAULT_VOLUME_NORM) * 100.0,
            None => 0.0,
        }
    }

    unsafe fn plainParamToNormalized(&self, id: u32, plain_value: f64) -> f64 {
        match Param::from_raw(id) {
            Some(Param::NegDelay) => (plain_value.abs() / MAX_NEG_DELAY_MS).clamp(0.0, 1.0),
            Some(Param::Volume) => ((plain_value / 100.0) * DEFAULT_VOLUME_NORM).clamp(0.0, 1.0),
            None => 0.0,
        }
    }

    unsafe fn getParamNormalized(&self, id: u32) -> f64 {
        match Param::from_raw(id) {
            Some(Param::NegDelay) => self.neg_delay_norm.get(),
            Some(Param::Volume) => self.volume_norm.get(),
            None => 0.0,
        }
    }

    unsafe fn setParamNormalized(&self, id: u32, value: f64) -> tresult {
        let v = value.clamp(0.0, 1.0);
        match Param::from_raw(id) {
            Some(Param::NegDelay) => {
                self.neg_delay_norm.set(v);
                kResultOk
            }
            Some(Param::Volume) => {
                self.volume_norm.set(v);
                kResultOk
            }
            None => kInvalidArgument,
        }
    }

    unsafe fn setComponentHandler(&self, _handler: *mut IComponentHandler) -> tresult {
        kResultOk
    }

    unsafe fn createView(&self, _name: *const c_char) -> *mut IPlugView {
        ptr::null_mut()
    }
}

/// VST3 plugin factory implementing both `IPluginFactory` and `IPluginFactory2`.
struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory, IPluginFactory2);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `&mut *info`:
        // - `info` is non-null and points to writable `PFactoryInfo`.
        // Maintained by:
        // - Explicit null check above.
        // Trusted callees: none.
        let info = unsafe { &mut *info };
        copy_cstring(PLUGIN_VENDOR, &mut info.vendor);
        copy_cstring("https://localhost", &mut info.url);
        copy_cstring("noreply@localhost", &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as int32;
        kResultOk
    }

    unsafe fn countClasses(&self) -> i32 {
        2
    }

    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `info` checked non-null above.
        let info = unsafe { &mut *info };
        match index {
            0 => {
                info.cid = PROCESSOR_CID;
                info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
                copy_cstring("Audio Module Class", &mut info.category);
                copy_cstring(PLUGIN_NAME, &mut info.name);
                kResultOk
            }
            1 => {
                info.cid = CONTROLLER_CID;
                info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
                copy_cstring("Component Controller Class", &mut info.category);
                copy_cstring(PLUGIN_NAME, &mut info.name);
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }

    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        if cid.is_null() || iid.is_null() || obj.is_null() {
            return kInvalidArgument;
        }
        // SAFETY:
        // Required by `*(cid.cast::<TUID>())`:
        // - `cid` is a non-null 16-byte `TUID` (`[i8; 16]`, alignment 1).
        // Maintained by:
        // - Explicit null check above; `TUID` has 1-byte alignment.
        // Trusted callees: `ComWrapper::to_com_ptr`.
        let requested_cid = unsafe { *cid.cast::<TUID>() };
        let instance: Option<ComPtr<FUnknown>> = if requested_cid == PROCESSOR_CID {
            ComWrapper::new(NegDelayProcessor::new()).to_com_ptr::<FUnknown>()
        } else if requested_cid == CONTROLLER_CID {
            ComWrapper::new(NegDelayController::new()).to_com_ptr::<FUnknown>()
        } else {
            None
        };

        let Some(instance) = instance else {
            return kInvalidArgument;
        };
        let ptr = instance.as_ptr();
        // SAFETY:
        // Required by `queryInterface`:
        // - `ptr` is a live `ComPtr<FUnknown>` created by `ComWrapper`; `iid` and `obj` are non-null.
        // Maintained by:
        // - `instance` stays alive until `queryInterface` increments refcount into `*obj`, then drops its own ref.
        // Trusted callees: `com_scrape_types` generated `queryInterface`.
        unsafe { ((*(*ptr).vtbl).queryInterface)(ptr, iid.cast::<TUID>(), obj) }
    }
}

impl IPluginFactory2Trait for Factory {
    unsafe fn getClassInfo2(&self, index: i32, info: *mut PClassInfo2) -> tresult {
        if info.is_null() {
            return kInvalidArgument;
        }
        // SAFETY: `info` checked non-null above.
        let info = unsafe { &mut *info };
        match index {
            0 => {
                info.cid = PROCESSOR_CID;
                info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
                copy_cstring("Audio Module Class", &mut info.category);
                copy_cstring(PLUGIN_NAME, &mut info.name);
                info.classFlags = 0;
                copy_cstring("Fx|Delay", &mut info.subCategories);
                copy_cstring(PLUGIN_VENDOR, &mut info.vendor);
                copy_cstring("0.1.0", &mut info.version);
                copy_cstring("VST 3.7.9", &mut info.sdkVersion);
                kResultOk
            }
            1 => {
                info.cid = CONTROLLER_CID;
                info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
                copy_cstring("Component Controller Class", &mut info.category);
                copy_cstring(PLUGIN_NAME, &mut info.name);
                info.classFlags = 0;
                copy_cstring("", &mut info.subCategories);
                copy_cstring(PLUGIN_VENDOR, &mut info.vendor);
                copy_cstring("0.1.0", &mut info.version);
                copy_cstring("VST 3.7.9", &mut info.sdkVersion);
                kResultOk
            }
            _ => kInvalidArgument,
        }
    }
}

/// Windows VST3 DLL entry hook.
#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "system" fn InitDll() -> bool {
    true
}

/// Windows VST3 DLL exit hook.
#[cfg(target_os = "windows")]
#[unsafe(no_mangle)]
pub extern "system" fn ExitDll() -> bool {
    true
}

/// Standard VST3 factory export symbol queried by DAWs and plugin scanners.
#[unsafe(no_mangle)]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    match ComWrapper::new(Factory).to_com_ptr::<IPluginFactory>() {
        Some(ptr) => ptr.into_raw(),
        None => ptr::null_mut(),
    }
}
