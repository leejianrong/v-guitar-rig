//! Loads the VST3 entry point the way a host does (factory, component, processor, controller) and
//! drives it through the COM interfaces with a fake host. Only built with `--features vst3`.
#![cfg(feature = "vst3")]
#![allow(non_snake_case, non_upper_case_globals)]

use rig_plugin::engine::LATENCY;
use rig_plugin::vst3::GetPluginFactory;
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::path::PathBuf;
use vst3::{Class, ComPtr, ComWrapper, Interface, Steinberg::Vst::*, Steinberg::*};

fn golden(name: &str) -> Vec<f32> {
    let dir =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/dsp-host/test-data/presets");
    std::fs::read(dir.join(name))
        .unwrap()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

struct Stream {
    bytes: RefCell<Vec<u8>>,
    pos: Cell<usize>,
}
impl Class for Stream {
    type Interfaces = (IBStream,);
}
impl IBStreamTrait for Stream {
    unsafe fn read(&self, buf: *mut c_void, n: i32, got: *mut i32) -> tresult {
        let b = self.bytes.borrow();
        let take = (n as usize).min(b.len() - self.pos.get());
        std::ptr::copy_nonoverlapping(b.as_ptr().add(self.pos.get()), buf as *mut u8, take);
        self.pos.set(self.pos.get() + take);
        *got = take as i32;
        kResultOk
    }
    unsafe fn write(&self, buf: *mut c_void, n: i32, put: *mut i32) -> tresult {
        self.bytes
            .borrow_mut()
            .extend_from_slice(std::slice::from_raw_parts(buf as *const u8, n as usize));
        *put = n;
        kResultOk
    }
    unsafe fn seek(&self, _p: i64, _m: i32, _r: *mut i64) -> tresult {
        self.pos.set(0);
        kResultOk
    }
    unsafe fn tell(&self, p: *mut i64) -> tresult {
        *p = self.pos.get() as i64;
        kResultOk
    }
}

struct Queue {
    id: u32,
    value: f64,
}
impl Class for Queue {
    type Interfaces = (IParamValueQueue,);
}
impl IParamValueQueueTrait for Queue {
    unsafe fn getParameterId(&self) -> u32 {
        self.id
    }
    unsafe fn getPointCount(&self) -> i32 {
        1
    }
    unsafe fn getPoint(&self, _i: i32, offset: *mut i32, value: *mut f64) -> tresult {
        *offset = 0;
        *value = self.value;
        kResultTrue
    }
    unsafe fn addPoint(&self, _o: i32, _v: f64, _i: *mut i32) -> tresult {
        kResultFalse
    }
}
struct Changes {
    queues: Vec<ComPtr<IParamValueQueue>>,
}
impl Class for Changes {
    type Interfaces = (IParameterChanges,);
}
impl IParameterChangesTrait for Changes {
    unsafe fn getParameterCount(&self) -> i32 {
        self.queues.len() as i32
    }
    unsafe fn getParameterData(&self, i: i32) -> *mut IParamValueQueue {
        self.queues[i as usize].as_ptr()
    }
    unsafe fn addParameterData(&self, _id: *const u32, _i: *mut i32) -> *mut IParamValueQueue {
        std::ptr::null_mut()
    }
}

fn changes(list: &[(u32, f64)]) -> ComWrapper<Changes> {
    let queues = list
        .iter()
        .map(|(id, value)| {
            ComWrapper::new(Queue {
                id: *id,
                value: *value,
            })
            .to_com_ptr::<IParamValueQueue>()
            .unwrap()
        })
        .collect();
    ComWrapper::new(Changes { queues })
}

const PROCESSOR: [u8; 16] =
    unsafe { std::mem::transmute(vst3::uid(0x5D1B8A31, 0x7C0E4F59, 0x9A3E21C4, 0xB6D07E15)) };

struct Plugin {
    component: ComPtr<IComponent>,
    processor: ComPtr<IAudioProcessor>,
    channels: usize,
}

fn load(channels: u32) -> Plugin {
    let factory = unsafe { ComPtr::from_raw(GetPluginFactory()) }.unwrap();
    let mut obj: *mut c_void = std::ptr::null_mut();
    let cid: TUID = unsafe { std::mem::transmute(PROCESSOR) };
    let r = unsafe {
        factory.createInstance(cid.as_ptr(), IComponent::IID.as_ptr() as *const _, &mut obj)
    };
    assert_eq!(r, kResultOk);
    let component = unsafe { ComPtr::from_raw(obj as *mut IComponent) }.unwrap();
    let processor = component.cast::<IAudioProcessor>().unwrap();
    unsafe {
        assert_eq!(component.initialize(std::ptr::null_mut()), kResultOk);
        let mut arr = if channels == 2 {
            SpeakerArr::kStereo
        } else {
            SpeakerArr::kMono
        };
        let mut out = arr;
        assert_eq!(
            processor.setBusArrangements(&mut arr, 1, &mut out, 1),
            kResultTrue
        );
        let mut setup = ProcessSetup {
            processMode: 0,
            symbolicSampleSize: 0,
            maxSamplesPerBlock: 512,
            sampleRate: 48_000.0,
        };
        assert_eq!(processor.setupProcessing(&mut setup), kResultOk);
        assert_eq!(component.setActive(1), kResultOk);
        assert_eq!(processor.setProcessing(1), kResultOk);
    }
    Plugin {
        component,
        processor,
        channels: channels as usize,
    }
}

impl Plugin {
    /// One host call: `input` in place, with optional parameter changes.
    fn run(
        &self,
        chans: &mut [Vec<f32>],
        at: usize,
        n: usize,
        params: Option<&ComWrapper<Changes>>,
    ) {
        let mut ptrs: Vec<*mut f32> = chans.iter_mut().map(|c| c[at..].as_mut_ptr()).collect();
        let mut bus = AudioBusBuffers {
            numChannels: ptrs.len() as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 {
                channelBuffers32: ptrs.as_mut_ptr(),
            },
        };
        let list = params.map(|p| p.to_com_ptr::<IParameterChanges>().unwrap());
        let mut data = ProcessData {
            processMode: 0,
            symbolicSampleSize: 0,
            numSamples: n as i32,
            numInputs: 1,
            numOutputs: 1,
            inputs: &mut bus,
            outputs: &mut bus,
            inputParameterChanges: list.as_ref().map_or(std::ptr::null_mut(), |l| l.as_ptr()),
            outputParameterChanges: std::ptr::null_mut(),
            inputEvents: std::ptr::null_mut(),
            outputEvents: std::ptr::null_mut(),
            processContext: std::ptr::null_mut(),
        };
        assert_eq!(unsafe { self.processor.process(&mut data) }, kResultOk);
    }

    fn render(&self, input: &[f32], chunk: usize) -> Vec<f32> {
        let mut ch = vec![input.to_vec(); self.channels];
        let mut at = 0;
        while at < input.len() {
            let n = chunk.min(input.len() - at);
            self.run(&mut ch, at, n, None);
            at += n;
        }
        ch.swap_remove(0)
    }
}

#[test]
fn the_factory_lists_a_processor_and_a_controller() {
    let factory = unsafe { ComPtr::from_raw(GetPluginFactory()) }.unwrap();
    unsafe {
        assert_eq!(factory.countClasses(), 2);
        let mut info: PClassInfo = std::mem::zeroed();
        assert_eq!(factory.getClassInfo(0, &mut info), kResultOk);
        let cat: String = info
            .category
            .iter()
            .take_while(|c| **c != 0)
            .map(|c| *c as u8 as char)
            .collect();
        assert_eq!(cat, "Audio Module Class");
    }
}

#[test]
fn it_reports_its_latency_and_renders_the_typescript_golden_after_it() {
    let p = load(2);
    assert_eq!(unsafe { p.processor.getLatencySamples() }, LATENCY as u32);
    let input = golden("input.f32");
    let want = golden("glass-clean.f32");
    for chunk in [128, 100, 511] {
        let p = load(2);
        let out = p.render(&input, chunk);
        let n = input.len() - LATENCY;
        let worst = out[LATENCY..LATENCY + n]
            .iter()
            .zip(&want[..n])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 1e-5, "chunk {chunk}: worst difference {worst}");
    }
}

#[test]
fn automation_moves_the_master_trim_and_selects_a_preset() {
    let input = golden("input.f32");
    let rms =
        |x: &[f32]| (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let base = load(2).render(&input, 128);
    // master (id 7) at normalized 0 is -12 dB
    let p = load(2);
    let mut ch = vec![input.clone(), input.clone()];
    let c = changes(&[(7, 0.0)]);
    p.run(&mut ch, 0, 128, Some(&c));
    let mut at = 128;
    while at < input.len() {
        let n = 128.min(input.len() - at);
        p.run(&mut ch, at, n, None);
        at += n;
    }
    let db = 20.0 * (rms(&ch[0][20_000..]) / rms(&base[20_000..])).log10();
    assert!((db + 12.0).abs() < 0.2, "master moved the level by {db} dB");

    // preset (id 0) to the last one: the sound changes once the new chains are built and faded in
    let q = load(2);
    let mut ch = vec![input.clone(), input.clone()];
    q.run(&mut ch, 0, 128, Some(&changes(&[(0, 1.0)])));
    let mut at = 128;
    while at < input.len() {
        let n = 128.min(input.len() - at);
        q.run(&mut ch, at, n, None);
        if at == 4096 {
            std::thread::sleep(std::time::Duration::from_millis(300)); // the build runs on its own thread
        }
        at += n;
    }
    let changed = ch[0][30_000..]
        .iter()
        .zip(&base[30_000..])
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(changed > 0.01, "the preset change was not applied");
}

#[test]
fn state_round_trips_and_the_controller_formats_values() {
    let a = load(2);
    let stream = ComWrapper::new(Stream {
        bytes: RefCell::new(vec![]),
        pos: Cell::new(0),
    });
    let s = stream.to_com_ptr::<IBStream>().unwrap();
    let c = changes(&[(0, 7.0 / 12.0), (7, 0.25)]);
    let mut ch = vec![vec![0.0; 128], vec![0.0; 128]];
    a.run(&mut ch, 0, 128, Some(&c));
    unsafe { assert_eq!(a.component.getState(s.as_ptr()), kResultOk) };
    assert_eq!(stream.bytes.borrow().len(), 64);

    // a fresh instance restores it, and its controller reports the same values and names
    let b = load(2);
    unsafe {
        s.seek(0, 0, std::ptr::null_mut());
        assert_eq!(b.component.setState(s.as_ptr()), kResultOk);
    }
    let factory = unsafe { ComPtr::from_raw(GetPluginFactory()) }.unwrap();
    let mut obj: *mut c_void = std::ptr::null_mut();
    let cid: TUID = vst3::uid(0x2F6E94C8, 0x13A74B0D, 0x8C5A7E92, 0x40F1D3A6);
    unsafe {
        assert_eq!(
            factory.createInstance(
                cid.as_ptr(),
                IEditController::IID.as_ptr() as *const _,
                &mut obj
            ),
            kResultOk
        )
    };
    let ctl = unsafe { ComPtr::from_raw(obj as *mut IEditController) }.unwrap();
    unsafe {
        s.seek(0, 0, std::ptr::null_mut());
        assert_eq!(ctl.setComponentState(s.as_ptr()), kResultOk);
        assert_eq!(ctl.getParameterCount(), 8);
        assert!((ctl.getParamNormalized(0) - 7.0 / 12.0).abs() < 1e-9);
        assert!((ctl.getParamNormalized(7) - 0.25).abs() < 1e-9);
        let mut text: String128 = [0; 128];
        ctl.getParamStringByValue(0, 7.0 / 12.0, &mut text);
        let shown = String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0).unwrap()]);
        assert!(
            !shown.is_empty() && shown != "7",
            "preset shows its name, got {shown:?}"
        );
        let mut info: ParameterInfo = std::mem::zeroed();
        ctl.getParameterInfo(0, &mut info);
        assert_eq!(info.stepCount, 12);
        ctl.getParameterInfo(7, &mut info);
        assert_eq!(info.stepCount, 0);
        assert!((info.defaultNormalizedValue - 0.5).abs() < 1e-9);
    }
}
