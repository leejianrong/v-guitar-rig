//! The rig as a VST3 effect, from the same engine and parameter table as the CLAP build (ADR-0010). It
//! uses the `vst3` bindings (MIT or Apache-2.0), not nih-plug's GPL-flagged ones, and implements the
//! processor, the edit controller and the factory by hand.
#![allow(non_snake_case, non_upper_case_globals, non_camel_case_types)]

use crate::engine::{presets, ChainSet, Engine, Preset, Trims, LATENCY};
use crate::table::{ParamDef, PARAMS};
use std::ffi::{c_char, c_void, CString};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use vst3::{uid, Class, ComRef, ComWrapper, Steinberg::Vst::*, Steinberg::*};

const NAME: &str = "Virtual Guitar Rig";
const PROCESSOR_ID: TUID = uid(0x5D1B8A31, 0x7C0E4F59, 0x9A3E21C4, 0xB6D07E15);
const CONTROLLER_ID: TUID = uid(0x2F6E94C8, 0x13A74B0D, 0x8C5A7E92, 0x40F1D3A6);

fn copy_cstring(src: &str, dst: &mut [c_char]) {
    let c = CString::new(src).unwrap_or_default();
    let bytes = c.as_bytes_with_nul();
    for (d, s) in dst.iter_mut().zip(bytes) {
        *d = *s as c_char;
    }
    if bytes.len() > dst.len() {
        if let Some(last) = dst.last_mut() {
            *last = 0;
        }
    }
}

fn copy_wstring(src: &str, dst: &mut [TChar]) {
    let mut n = 0;
    for (d, s) in dst.iter_mut().zip(src.encode_utf16()) {
        *d = s as TChar;
        n += 1;
    }
    if n < dst.len() {
        dst[n] = 0;
    } else if let Some(last) = dst.last_mut() {
        *last = 0;
    }
}

unsafe fn read_wstring(p: *const TChar) -> String {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    String::from_utf16_lossy(slice::from_raw_parts(p, n))
}

fn shown(d: &ParamDef, plain: f64, names: &[Preset]) -> String {
    if d.id == "preset" {
        names
            .get(plain as usize)
            .map(|p| p.name.clone())
            .unwrap_or_default()
    } else if d.unit.is_empty() {
        format!("{plain:.2}")
    } else {
        format!("{plain:.1} {}", d.unit)
    }
}

/// State is eight little-endian f64 normalized values in table order, so a host's saved project loads
/// back into the same knobs.
fn write_state(stream: *mut IBStream, values: &[f64; 8]) -> tresult {
    let Some(s) = (unsafe { ComRef::from_raw(stream) }) else {
        return kInvalidArgument;
    };
    let mut bytes = Vec::with_capacity(64);
    for v in values {
        bytes.extend_from_slice(&v.to_le_bytes());
    }
    let mut written = 0;
    unsafe {
        s.write(
            bytes.as_mut_ptr() as *mut c_void,
            bytes.len() as i32,
            &mut written,
        )
    };
    if written as usize == bytes.len() {
        kResultOk
    } else {
        kResultFalse
    }
}

fn read_state(stream: *mut IBStream) -> Option<[f64; 8]> {
    let s = unsafe { ComRef::from_raw(stream) }?;
    let mut bytes = [0u8; 64];
    let mut got = 0;
    unsafe { s.read(bytes.as_mut_ptr() as *mut c_void, 64, &mut got) };
    if got != 64 {
        return None;
    }
    let mut out = [0.0; 8];
    for (i, v) in out.iter_mut().enumerate() {
        *v = f64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap()).clamp(0.0, 1.0);
    }
    Some(out)
}

/// Builds preset chains off the audio thread and takes retired ones to free.
struct Builder {
    want: Mutex<Option<usize>>,
    wake: Condvar,
    stop: AtomicBool,
    ready: Mutex<Option<Box<ChainSet>>>,
    retired: Mutex<Option<Box<ChainSet>>>,
}

pub struct Processor {
    values: [AtomicU64; 8],
    engine: Mutex<Option<Engine>>,
    builder: Arc<Builder>,
    channels: AtomicU32,
    rate: Mutex<f64>,
    requested: AtomicU32,
    bank: Arc<Vec<Preset>>,
    worker: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl Class for Processor {
    type Interfaces = (IComponent, IAudioProcessor, IProcessContextRequirements);
}

fn defaults() -> [AtomicU64; 8] {
    std::array::from_fn(|i| AtomicU64::new(PARAMS[i].default_normalized().to_bits()))
}

impl Processor {
    fn new() -> Self {
        Self {
            values: defaults(),
            engine: Mutex::new(None),
            builder: Arc::new(Builder {
                want: Mutex::new(None),
                wake: Condvar::new(),
                stop: AtomicBool::new(false),
                ready: Mutex::new(None),
                retired: Mutex::new(None),
            }),
            channels: AtomicU32::new(2),
            rate: Mutex::new(48_000.0),
            requested: AtomicU32::new(0),
            bank: Arc::new(presets()),
            worker: Mutex::new(None),
        }
    }

    fn get(&self, i: usize) -> f64 {
        PARAMS[i].to_plain(f64::from_bits(self.values[i].load(Ordering::Relaxed)))
    }

    fn start_worker(&self, rate: f64, channels: usize) {
        self.stop_worker();
        self.builder.stop.store(false, Ordering::Relaxed);
        let (b, bank) = (self.builder.clone(), self.bank.clone());
        *self.worker.lock().unwrap() = Some(std::thread::spawn(move || loop {
            let mut want = b.want.lock().unwrap();
            while want.is_none() && !b.stop.load(Ordering::Relaxed) {
                want = b.wake.wait(want).unwrap();
                drop(b.retired.lock().unwrap().take()); // free what the audio thread gave back
            }
            if b.stop.load(Ordering::Relaxed) {
                return;
            }
            let n = want.take().unwrap();
            drop(want);
            let set = ChainSet::build(&bank[n.min(bank.len() - 1)], rate, channels);
            *b.ready.lock().unwrap() = Some(set);
        }));
    }

    fn stop_worker(&self) {
        self.builder.stop.store(true, Ordering::Relaxed);
        self.builder.wake.notify_all();
        if let Some(h) = self.worker.lock().unwrap().take() {
            let _ = h.join();
        }
    }
}

impl Drop for Processor {
    fn drop(&mut self) {
        self.stop_worker();
    }
}

impl IPluginBaseTrait for Processor {
    unsafe fn initialize(&self, _c: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        self.stop_worker();
        kResultOk
    }
}

impl IComponentTrait for Processor {
    unsafe fn getControllerClassId(&self, id: *mut TUID) -> tresult {
        *id = CONTROLLER_ID;
        kResultOk
    }
    unsafe fn setIoMode(&self, _m: IoMode) -> tresult {
        kResultOk
    }
    unsafe fn getBusCount(&self, media: MediaType, dir: BusDirection) -> i32 {
        match (media as MediaTypes, dir as BusDirections) {
            (MediaTypes_::kAudio, BusDirections_::kInput | BusDirections_::kOutput) => 1,
            _ => 0,
        }
    }
    unsafe fn getBusInfo(
        &self,
        media: MediaType,
        dir: BusDirection,
        index: i32,
        bus: *mut BusInfo,
    ) -> tresult {
        if media as MediaTypes != MediaTypes_::kAudio || index != 0 {
            return kInvalidArgument;
        }
        let input = match dir as BusDirections {
            BusDirections_::kInput => true,
            BusDirections_::kOutput => false,
            _ => return kInvalidArgument,
        };
        let bus = &mut *bus;
        bus.mediaType = MediaTypes_::kAudio as MediaType;
        bus.direction = dir;
        bus.channelCount = self.channels.load(Ordering::Relaxed) as i32;
        copy_wstring(if input { "Input" } else { "Output" }, &mut bus.name);
        bus.busType = BusTypes_::kMain as BusType;
        bus.flags = BusInfo_::BusFlags_::kDefaultActive;
        kResultOk
    }
    unsafe fn getRoutingInfo(&self, _i: *mut RoutingInfo, _o: *mut RoutingInfo) -> tresult {
        kNotImplemented
    }
    unsafe fn activateBus(&self, _m: MediaType, _d: BusDirection, _i: i32, _s: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setActive(&self, _s: TBool) -> tresult {
        kResultOk
    }
    unsafe fn setState(&self, state: *mut IBStream) -> tresult {
        match read_state(state) {
            Some(v) => {
                for (a, b) in self.values.iter().zip(v) {
                    a.store(b.to_bits(), Ordering::Relaxed);
                }
                kResultOk
            }
            None => kResultFalse,
        }
    }
    unsafe fn getState(&self, state: *mut IBStream) -> tresult {
        let v: [f64; 8] =
            std::array::from_fn(|i| f64::from_bits(self.values[i].load(Ordering::Relaxed)));
        write_state(state, &v)
    }
}

impl IAudioProcessorTrait for Processor {
    unsafe fn setBusArrangements(
        &self,
        ins: *mut SpeakerArrangement,
        n_in: i32,
        outs: *mut SpeakerArrangement,
        n_out: i32,
    ) -> tresult {
        if n_in != 1 || n_out != 1 || *ins != *outs {
            return kResultFalse;
        }
        let channels = match *ins {
            SpeakerArr::kStereo => 2,
            SpeakerArr::kMono => 1,
            _ => return kResultFalse,
        };
        self.channels.store(channels, Ordering::Relaxed);
        kResultTrue
    }
    unsafe fn getBusArrangement(
        &self,
        _dir: BusDirection,
        index: i32,
        arr: *mut SpeakerArrangement,
    ) -> tresult {
        if index != 0 {
            return kInvalidArgument;
        }
        *arr = if self.channels.load(Ordering::Relaxed) == 1 {
            SpeakerArr::kMono
        } else {
            SpeakerArr::kStereo
        };
        kResultOk
    }
    unsafe fn canProcessSampleSize(&self, size: i32) -> tresult {
        if size as SymbolicSampleSizes == SymbolicSampleSizes_::kSample32 {
            kResultOk
        } else {
            kNotImplemented
        }
    }
    unsafe fn getLatencySamples(&self) -> u32 {
        LATENCY as u32
    }
    unsafe fn setupProcessing(&self, setup: *mut ProcessSetup) -> tresult {
        let rate = (*setup).sampleRate;
        let channels = self.channels.load(Ordering::Relaxed) as usize;
        *self.rate.lock().unwrap() = rate;
        let want = self.get(0) as usize;
        self.requested.store(want as u32, Ordering::Relaxed);
        let set = ChainSet::build(&self.bank[want], rate, channels);
        *self.engine.lock().unwrap() = Some(Engine::new(set, rate));
        self.start_worker(rate, channels);
        kResultOk
    }
    unsafe fn setProcessing(&self, _s: TBool) -> tresult {
        kResultOk
    }
    unsafe fn process(&self, data: *mut ProcessData) -> tresult {
        let d = &*data;
        if let Some(changes) = ComRef::from_raw(d.inputParameterChanges) {
            for i in 0..changes.getParameterCount() {
                let Some(q) = ComRef::from_raw(changes.getParameterData(i)) else {
                    continue;
                };
                let id = q.getParameterId() as usize;
                let points = q.getPointCount();
                if id < 8 && points > 0 {
                    let (mut offset, mut value) = (0, 0.0);
                    if q.getPoint(points - 1, &mut offset, &mut value) == kResultTrue {
                        self.values[id].store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                    }
                }
            }
        }
        if d.numInputs != 1 || d.numOutputs != 1 || d.numSamples <= 0 {
            return kResultOk;
        }
        let n = d.numSamples as usize;
        let (inp, out) = (&*d.inputs, &*d.outputs);
        let ch = (out.numChannels as usize).min(2);
        if inp.numChannels != out.numChannels || ch == 0 {
            return kResultOk;
        }
        let in_ptrs = slice::from_raw_parts(inp.__field0.channelBuffers32, ch);
        let out_ptrs = slice::from_raw_parts(out.__field0.channelBuffers32, ch);
        for c in 0..ch {
            if in_ptrs[c] != out_ptrs[c] {
                ptr::copy_nonoverlapping(in_ptrs[c], out_ptrs[c], n);
            }
        }
        let Ok(mut guard) = self.engine.try_lock() else {
            return kResultOk;
        };
        let Some(engine) = guard.as_mut() else {
            return kResultOk;
        };
        if engine.channels() != ch {
            return kResultOk;
        }
        let want = self.get(0) as u32;
        if want != self.requested.load(Ordering::Relaxed) {
            if let Ok(mut w) = self.builder.want.try_lock() {
                *w = Some(want as usize);
                self.requested.store(want, Ordering::Relaxed);
                self.builder.wake.notify_one();
            }
        }
        if let Ok(mut slot) = self.builder.ready.try_lock() {
            if let Some(set) = slot.take() {
                drop(slot);
                if let Some(old) = engine.install(set) {
                    self.retire(old);
                }
            }
        }
        if let Some(done) = engine.take_finished() {
            self.retire(done);
        }
        engine.set_trims(Trims {
            gain: self.get(3),
            bass: self.get(4),
            mid: self.get(5),
            treble: self.get(6),
            master_db: self.get(7),
        });
        engine.set_gains_db(self.get(1), self.get(2));
        let mut l = slice::from_raw_parts_mut(out_ptrs[0], n);
        if ch == 2 {
            let mut r = slice::from_raw_parts_mut(out_ptrs[1], n);
            engine.process(&mut [&mut l, &mut r]);
        } else {
            engine.process(&mut [&mut l]);
        }
        kResultOk
    }
    unsafe fn getTailSamples(&self) -> u32 {
        0
    }
}

impl Processor {
    /// Hand a retired set to the worker to free; if it is busy, keep it for the next call.
    fn retire(&self, set: Box<ChainSet>) {
        match self.builder.retired.try_lock() {
            Ok(mut slot) if slot.is_none() => {
                *slot = Some(set);
                drop(slot);
                self.builder.wake.notify_one();
            }
            _ => std::mem::forget(set), // rare; a leaked chain beats freeing on the audio thread
        }
    }
}

impl IProcessContextRequirementsTrait for Processor {
    unsafe fn getProcessContextRequirements(&self) -> u32 {
        0
    }
}

pub struct Controller {
    values: [AtomicU64; 8],
    bank: Vec<Preset>,
}

impl Class for Controller {
    type Interfaces = (IEditController,);
}

impl Controller {
    fn new() -> Self {
        Self {
            values: defaults(),
            bank: presets(),
        }
    }
}

impl IPluginBaseTrait for Controller {
    unsafe fn initialize(&self, _c: *mut FUnknown) -> tresult {
        kResultOk
    }
    unsafe fn terminate(&self) -> tresult {
        kResultOk
    }
}

impl IEditControllerTrait for Controller {
    unsafe fn setComponentState(&self, state: *mut IBStream) -> tresult {
        match read_state(state) {
            Some(v) => {
                for (a, b) in self.values.iter().zip(v) {
                    a.store(b.to_bits(), Ordering::Relaxed);
                }
                kResultOk
            }
            None => kResultFalse,
        }
    }
    unsafe fn setState(&self, _s: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getState(&self, _s: *mut IBStream) -> tresult {
        kResultOk
    }
    unsafe fn getParameterCount(&self) -> i32 {
        PARAMS.len() as i32
    }
    unsafe fn getParameterInfo(&self, index: i32, info: *mut ParameterInfo) -> tresult {
        let Some(d) = PARAMS.get(index as usize) else {
            return kInvalidArgument;
        };
        let info = &mut *info;
        info.id = index as u32;
        copy_wstring(d.name, &mut info.title);
        copy_wstring(d.name, &mut info.shortTitle);
        copy_wstring(d.unit, &mut info.units);
        info.stepCount = d.steps as i32;
        info.defaultNormalizedValue = d.default_normalized();
        info.unitId = 0;
        info.flags = ParameterInfo_::ParameterFlags_::kCanAutomate
            | if d.steps > 0 {
                ParameterInfo_::ParameterFlags_::kIsList
            } else {
                0
            };
        kResultOk
    }
    unsafe fn getParamStringByValue(
        &self,
        id: u32,
        normalized: f64,
        out: *mut String128,
    ) -> tresult {
        let Some(d) = PARAMS.get(id as usize) else {
            return kInvalidArgument;
        };
        copy_wstring(&shown(d, d.to_plain(normalized), &self.bank), &mut *out);
        kResultOk
    }
    unsafe fn getParamValueByString(&self, id: u32, text: *mut TChar, out: *mut f64) -> tresult {
        let Some(d) = PARAMS.get(id as usize) else {
            return kInvalidArgument;
        };
        let s = read_wstring(text);
        if d.id == "preset" {
            if let Some(i) = self
                .bank
                .iter()
                .position(|p| p.name.eq_ignore_ascii_case(s.trim()))
            {
                *out = d.to_normalized(i as f64);
                return kResultOk;
            }
        }
        let number: String = s
            .chars()
            .take_while(|c| c.is_ascii_digit() || "+-.".contains(*c))
            .collect();
        match number.parse::<f64>() {
            Ok(v) => {
                *out = d.to_normalized(v);
                kResultOk
            }
            Err(_) => kInvalidArgument,
        }
    }
    unsafe fn normalizedParamToPlain(&self, id: u32, n: f64) -> f64 {
        PARAMS.get(id as usize).map_or(0.0, |d| d.to_plain(n))
    }
    unsafe fn plainParamToNormalized(&self, id: u32, p: f64) -> f64 {
        PARAMS.get(id as usize).map_or(0.0, |d| d.to_normalized(p))
    }
    unsafe fn getParamNormalized(&self, id: u32) -> f64 {
        self.values
            .get(id as usize)
            .map_or(0.0, |v| f64::from_bits(v.load(Ordering::Relaxed)))
    }
    unsafe fn setParamNormalized(&self, id: u32, value: f64) -> tresult {
        match self.values.get(id as usize) {
            Some(v) => {
                v.store(value.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                kResultOk
            }
            None => kInvalidArgument,
        }
    }
    unsafe fn setComponentHandler(&self, _h: *mut IComponentHandler) -> tresult {
        kResultOk
    }
    unsafe fn createView(&self, _name: *const c_char) -> *mut IPlugView {
        ptr::null_mut() // host-generic controls first (ADR-0011)
    }
}

struct Factory;

impl Class for Factory {
    type Interfaces = (IPluginFactory,);
}

impl IPluginFactoryTrait for Factory {
    unsafe fn getFactoryInfo(&self, info: *mut PFactoryInfo) -> tresult {
        let info = &mut *info;
        copy_cstring("v-guitar-rig", &mut info.vendor);
        copy_cstring("https://github.com/leejianrong/v-guitar-rig", &mut info.url);
        copy_cstring("", &mut info.email);
        info.flags = PFactoryInfo_::FactoryFlags_::kUnicode as int32;
        kResultOk
    }
    unsafe fn countClasses(&self) -> i32 {
        2
    }
    unsafe fn getClassInfo(&self, index: i32, info: *mut PClassInfo) -> tresult {
        let info = &mut *info;
        let (cid, category) = match index {
            0 => (PROCESSOR_ID, "Audio Module Class"),
            1 => (CONTROLLER_ID, "Component Controller Class"),
            _ => return kInvalidArgument,
        };
        info.cid = cid;
        info.cardinality = PClassInfo_::ClassCardinality_::kManyInstances as int32;
        copy_cstring(category, &mut info.category);
        copy_cstring(NAME, &mut info.name);
        kResultOk
    }
    unsafe fn createInstance(
        &self,
        cid: FIDString,
        iid: FIDString,
        obj: *mut *mut c_void,
    ) -> tresult {
        let instance = match *(cid as *const TUID) {
            PROCESSOR_ID => ComWrapper::new(Processor::new()).to_com_ptr::<FUnknown>(),
            CONTROLLER_ID => ComWrapper::new(Controller::new()).to_com_ptr::<FUnknown>(),
            _ => None,
        };
        match instance {
            Some(i) => {
                let p = i.as_ptr();
                ((*(*p).vtbl).queryInterface)(p, iid as *mut TUID, obj)
            }
            None => kInvalidArgument,
        }
    }
}

#[cfg(target_os = "linux")]
#[no_mangle]
extern "system" fn ModuleEntry(_handle: *mut c_void) -> bool {
    true
}

#[cfg(target_os = "linux")]
#[no_mangle]
extern "system" fn ModuleExit() -> bool {
    true
}

#[no_mangle]
pub extern "system" fn GetPluginFactory() -> *mut IPluginFactory {
    ComWrapper::new(Factory)
        .to_com_ptr::<IPluginFactory>()
        .unwrap()
        .into_raw()
}
