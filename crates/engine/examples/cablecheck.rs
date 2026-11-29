//! Records the recording side of a virtual cable and prints the peak level every 100 ms.
//! Usage: cargo run -p boarder-engine --example cablecheck -- "Line 1" 3
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let needle = args.get(1).cloned().unwrap_or("Line 1".into()).to_lowercase();
    let secs: f32 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(3.0);
    let host = cpal::default_host();
    let dev = host
        .input_devices()
        .unwrap()
        .find(|d| d.to_string().to_lowercase().contains(&needle))
        .expect("cable input not found");
    println!("recording {}", dev);
    let cfg = dev.default_input_config().unwrap();
    assert_eq!(cfg.sample_format(), cpal::SampleFormat::F32, "expects f32 shared mode");
    let peak = Arc::new(Mutex::new(0f32));
    let p = peak.clone();
    let stream = dev
        .build_input_stream::<f32, _, _>(
            cfg.config(),
            move |d: &[f32], _| {
                let m = d.iter().fold(0f32, |a, s| a.max(s.abs()));
                let mut g = p.lock().unwrap();
                *g = g.max(m);
            },
            |e| eprintln!("{e}"),
            None,
        )
        .unwrap();
    stream.play().unwrap();
    let steps = (secs * 10.0) as usize;
    let mut line = String::new();
    for _ in 0..steps {
        std::thread::sleep(std::time::Duration::from_millis(100));
        let v = std::mem::take(&mut *peak.lock().unwrap());
        let db = if v > 0.0 { 20.0 * v.log10() } else { -120.0 };
        line.push_str(&format!("{db:.0} "));
    }
    println!("peak dBFS per 100 ms: {line}");
}
