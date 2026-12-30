//! Round-trip latency probe for the ADR-0012 gate (VGR-74): a JACK client that plays a click out and times
//! when it comes back in. Cable the interface's line output to an input (or link the ports in software to
//! measure the graph alone), leave the guitar unplugged, and run it. Prints one line per click, then a summary.
//!
//! The click is a 0.5 ms burst; the return is the first input sample over a threshold set from the noise
//! the input shows during the first half second, before any click is played.
use std::sync::mpsc::{sync_channel, SyncSender};
use std::time::Duration;

/// What one click came back as: frames from the first output sample to the first input sample over the
/// threshold, or `None` if nothing arrived before the next click was due.
pub type Result = Option<u64>;

pub struct Probe {
    sample_rate: u32,
    amp: f32,
    burst: u64,
    interval: u64,
    calibrate_until: u64,
    noise_peak: f32,
    threshold: f32,
    next_click: u64,
    waiting: bool,
    clicks_sent: usize,
    pub limit: usize,
}

impl Probe {
    pub fn new(sample_rate: u32, amp: f32, limit: usize) -> Self {
        let sr = u64::from(sample_rate);
        Probe {
            sample_rate,
            amp,
            burst: sr / 2000,
            interval: sr / 2,
            calibrate_until: sr / 2,
            noise_peak: 0.0,
            threshold: 0.0,
            next_click: sr / 2,
            waiting: false,
            clicks_sent: 0,
            limit,
        }
    }

    pub fn threshold(&self) -> f32 {
        self.threshold
    }

    pub fn done(&self) -> bool {
        self.clicks_sent >= self.limit && !self.waiting
    }

    /// One audio cycle starting at global frame `pos`: reads `input`, fills `output`, reports results.
    pub fn process(
        &mut self,
        pos: u64,
        input: &[f32],
        output: &mut [f32],
        mut report: impl FnMut(Result),
    ) {
        for (i, (x, y)) in input.iter().zip(output.iter_mut()).enumerate() {
            let g = pos + i as u64;
            *y = 0.0;
            if g < self.calibrate_until {
                self.noise_peak = self.noise_peak.max(x.abs());
                continue;
            }
            if self.threshold == 0.0 {
                self.threshold = (self.noise_peak * 4.0).max(0.02).min(self.amp * 0.5);
            }
            if self.waiting && g >= self.next_click {
                if x.abs() > self.threshold {
                    report(Some(g - self.next_click));
                    self.waiting = false;
                    self.next_click += self.interval;
                } else if g - self.next_click >= self.interval {
                    report(None);
                    self.waiting = false;
                    self.next_click += self.interval;
                }
            }
            if !self.waiting && self.clicks_sent < self.limit && g >= self.next_click {
                self.waiting = true;
                self.clicks_sent += 1;
            }
            if self.waiting && g >= self.next_click && g < self.next_click + self.burst {
                *y = self.amp;
            }
        }
    }

    pub fn ms(&self, frames: u64) -> f64 {
        frames as f64 * 1000.0 / f64::from(self.sample_rate)
    }
}

fn arg(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("rig-loopback [--count N] [--amp 0..1] [--out PORT] [--in PORT]\n\nRun under pw-jack. Without --out/--in, link the ports yourself:\n  pw-link rig_loopback:out <playback port>; pw-link <capture port> rig_loopback:in");
        return;
    }
    let count: usize = arg(&args, "--count")
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let amp: f32 = arg(&args, "--amp")
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.5);

    let (client, _status) = jack::Client::new("rig_loopback", jack::ClientOptions::NO_START_SERVER)
        .expect("could not reach JACK (run under pw-jack)");
    let sr = client.sample_rate() as u32;
    let buf = client.buffer_size();
    let mut out_port = client.register_port("out", jack::AudioOut).unwrap();
    let in_port = client.register_port("in", jack::AudioIn).unwrap();
    let out_name = out_port.name().unwrap();
    let in_name = in_port.name().unwrap();

    let (tx, rx) = sync_channel::<Result>(count + 4);
    let mut probe = Probe::new(sr, amp, count);
    let mut pos = 0u64;
    let process =
        jack::ClosureProcessHandler::new(move |_: &jack::Client, ps: &jack::ProcessScope| {
            let tx: &SyncSender<Result> = &tx;
            let input = in_port.as_slice(ps);
            let output = out_port.as_mut_slice(ps);
            probe.process(pos, input, output, |r| {
                let _ = tx.try_send(r);
            });
            pos += input.len() as u64;
            jack::Control::Continue
        });
    let active = client.activate_async((), process).unwrap();
    let c = active.as_client();
    if let Some(o) = arg(&args, "--out") {
        c.connect_ports_by_name(&out_name, &o)
            .expect("--out connect failed");
    }
    if let Some(i) = arg(&args, "--in") {
        c.connect_ports_by_name(&i, &in_name)
            .expect("--in connect failed");
    }
    println!(
        "{sr} Hz, buffer {buf} frames ({:.2} ms); {count} clicks, amp {amp}",
        f64::from(buf) * 1000.0 / f64::from(sr)
    );

    let ms = |f: u64| f as f64 * 1000.0 / f64::from(sr);
    let mut got: Vec<u64> = Vec::new();
    let mut missed = 0;
    for n in 1..=count {
        match rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Some(f)) => {
                println!("{n:>3}: {f} frames, {:.2} ms", ms(f));
                got.push(f);
            }
            Ok(None) => {
                println!("{n:>3}: no return (is it cabled and linked?)");
                missed += 1;
            }
            Err(_) => {
                println!("no result in 5 s; the ports are probably not linked");
                std::process::exit(1);
            }
        }
    }
    drop(active);
    if got.is_empty() {
        std::process::exit(1);
    }
    got.sort_unstable();
    println!(
        "min {:.2} ms, median {:.2} ms, max {:.2} ms; {} of {count} returned{}",
        ms(got[0]),
        ms(got[got.len() / 2]),
        ms(*got.last().unwrap()),
        got.len(),
        if missed > 0 {
            format!(", {missed} missed")
        } else {
            String::new()
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fake loopback: the output comes back `delay` frames later with a little noise.
    fn run(delay: usize, noise: f32, cycles: usize, block: usize, limit: usize) -> Vec<Result> {
        let mut probe = Probe::new(48_000, 0.5, limit);
        let mut line = vec![0.0f32; delay + block];
        let mut results = Vec::new();
        let mut seed = 12345u32;
        for c in 0..cycles {
            let mut input: Vec<f32> = line.drain(..block).collect();
            line.extend(std::iter::repeat_n(0.0, block));
            for x in input.iter_mut() {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                *x += noise * ((seed >> 8) as f32 / 8_388_608.0 - 1.0);
            }
            let mut output = vec![0.0f32; block];
            probe.process((c * block) as u64, &input, &mut output, |r| results.push(r));
            // place this cycle's output `delay` frames after its own start (line[0] is the next cycle's start)
            for (i, y) in output.iter().enumerate() {
                let at = delay + i - block;
                if delay + i >= block {
                    line[at] += y;
                }
            }
        }
        results
    }

    #[test]
    fn measures_the_delay_it_was_given() {
        let r = run(900, 0.001, 2400, 64, 5);
        assert_eq!(r.len(), 5);
        for x in r {
            assert_eq!(x, Some(900));
        }
    }

    #[test]
    fn reports_a_miss_when_nothing_returns() {
        let mut probe = Probe::new(48_000, 0.5, 2);
        let mut results = Vec::new();
        for c in 0..2000 {
            let mut out = vec![0.0; 64];
            probe.process(c * 64, &[0.0; 64], &mut out, |r| results.push(r));
        }
        assert_eq!(results, vec![None, None]);
    }

    #[test]
    fn ignores_its_own_noise_floor() {
        let r = run(480, 0.01, 1200, 128, 4);
        assert!(r.iter().all(|x| *x == Some(480)), "{r:?}");
    }
}
