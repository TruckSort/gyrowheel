#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, FontFamily, FontId, Layout, Margin, Rect, RichText,
    Rounding, Sense, Shape, Stroke, TextStyle,
};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn config_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("GyroWheel")
}

fn config_path() -> PathBuf {
    config_dir().join("config.json")
}

fn lock(m: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn load_settings() -> Settings {
    let mut s: Settings = std::fs::File::open(config_path())
        .ok()
        .and_then(|f| {
            let mut txt = String::new();
            let mut t = f.take(65536);
            t.read_to_string(&mut txt).ok()?;
            serde_json::from_str(&txt).ok()
        })
        .unwrap_or_default();
    s.sanitize();
    s
}

fn save_settings(s: &Settings) -> bool {
    let mut s = s.clone();
    s.sanitize();
    let dir = config_dir();
    if std::fs::create_dir_all(&dir).is_err() { return false; }
    let tmp = dir.join("config.json.tmp");
    let Ok(json) = serde_json::to_string_pretty(&s) else { return false };
    std::fs::write(&tmp, json).is_ok() && std::fs::rename(&tmp, config_path()).is_ok()
}

fn acquire_lock() -> Result<Option<std::fs::File>, ()> {
    let dir = config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let Ok(f) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join("app.lock")) else {
        return Ok(None);
    };
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Err(()),
        Err(_) => Ok(None),
    }
}

const BG: Color32 = Color32::from_rgb(10, 10, 13);
const CARD: Color32 = Color32::from_rgb(18, 18, 23);
const LINE: Color32 = Color32::from_rgb(58, 58, 70);
const RED: Color32 = Color32::from_rgb(230, 0, 18);
const ORANGE: Color32 = Color32::from_rgb(255, 140, 0);
const YELLOW: Color32 = Color32::from_rgb(255, 199, 0);
const GREEN: Color32 = Color32::from_rgb(16, 185, 129);
const TEXT: Color32 = Color32::from_rgb(243, 244, 246);
const MUTED: Color32 = Color32::from_rgb(161, 161, 170);

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(default)]
struct TrigCfg { mode: u8, start: f32, end: f32, strength: f32, freq: f32 }
impl Default for TrigCfg {
    fn default() -> Self { Self { mode: 0, start: 3.0, end: 6.0, strength: 4.0, freq: 30.0 } }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    range: f32,
    sens: f32,
    deadzone: f32,
    antidead: f32,
    gamma: f32,
    max_out: f32,
    smooth: f32,
    invert: bool,
    l2_dead: f32,
    r2_dead: f32,
    light_on: bool,
    light_rgb: [u8; 3],
    light_bright: f32,
    light_brake: bool,
    trig_on: bool,
    trig: [TrigCfg; 2],
}
impl Default for Settings {
    fn default() -> Self {
        Self { range: 90.0, sens: 1.0, deadzone: 0.5, antidead: 0.0, gamma: 1.0, max_out: 1.0,
               smooth: 0.0, invert: false, l2_dead: 0.0, r2_dead: 0.0,
               light_on: false, light_rgb: [230, 0, 18], light_bright: 1.0, light_brake: false,
               trig_on: false, trig: [TrigCfg::default(); 2] }
    }
}

impl Settings {
    fn sanitize(&mut self) {
        fn c(v: &mut f32, lo: f32, hi: f32, d: f32) {
            *v = if v.is_finite() { v.clamp(lo, hi) } else { d };
        }
        let d = Settings::default();
        c(&mut self.range, 20.0, 900.0, d.range);
        c(&mut self.sens, 0.5, 3.0, d.sens);
        c(&mut self.deadzone, 0.0, 10.0, d.deadzone);
        c(&mut self.antidead, 0.0, 0.3, d.antidead);
        c(&mut self.gamma, 0.5, 2.5, d.gamma);
        c(&mut self.max_out, 0.5, 1.0, d.max_out);
        c(&mut self.smooth, 0.0, 1.0, d.smooth);
        c(&mut self.l2_dead, 0.0, 0.3, d.l2_dead);
        c(&mut self.r2_dead, 0.0, 0.3, d.r2_dead);
        c(&mut self.light_bright, 0.05, 1.0, d.light_bright);
        for t in self.trig.iter_mut() {
            if t.mode > 3 { t.mode = 0; }
            c(&mut t.start, 0.0, 9.0, 3.0);
            c(&mut t.end, 2.0, 8.0, 6.0);
            c(&mut t.strength, 1.0, 8.0, 4.0);
            c(&mut t.freq, 1.0, 255.0, 30.0);
        }
    }
}

#[derive(Default, Clone)]
struct Shared {
    s: Settings,
    status: String,
    active: bool,
    angle: f32,
    out: f32,
    l2: u8,
    r2: u8,
    hz: f32,
    recenter: bool,
    gyro_off: bool,
    btn: [u8; 3],
    sticks: [u8; 4],
    ds5: bool,
    bat: Option<(u8, u8)>,
}

struct Pad { lx: u8, ly: u8, rx: u8, ry: u8, l2: u8, r2: u8, b: [u8; 3], imu: [([f32; 3], [f32; 3]); 3], n_imu: usize, bat: (u8, u8) }

fn parse(d: &[u8], ds5: bool) -> Pad {
    let v = |i: usize| i16::from_le_bytes([d[i], d[i + 1]]) as f32;
    let (bt, l2, r2, g) = if ds5 { (8, 5, 6, 16) } else { (5, 8, 9, 13) };
    let bat = if ds5 {
        let st = d[53];
        let (lvl, state) = ((st & 0x0F) as u32, (st >> 4) & 0x0F);
        let pct = (lvl * 10 + 5).min(100) as u8;
        match state { 1 => (pct, 1), 2 => (100, 2), _ => (pct, 0) }
    } else {
        let st = d[30];
        let lvl = (st & 0x0F) as u32;
        if st & 0x10 != 0 { ((lvl * 100 / 11).min(100) as u8, if lvl >= 11 { 2 } else { 1 }) }
        else { ((lvl * 100 / 8).min(100) as u8, 0) }
    };
    Pad {
        lx: d[1], ly: d[2], rx: d[3], ry: d[4], l2: d[l2], r2: d[r2],
        b: [d[bt], d[bt + 1], d[bt + 2]],
        imu: [
            ([0, 2, 4].map(|o| (v(g + o) / 16.4).to_radians()), [6, 8, 10].map(|o| v(g + o) / 8192.0)),
            ([0.0; 3], [0.0; 3]),
            ([0.0; 3], [0.0; 3]),
        ],
        n_imu: 1,
        bat,
    }
}

fn parse_switch(d: &[u8]) -> Pad {
    let at = |i: usize| i16::from_le_bytes([d[i], d[i + 1]]) as f32;
    let (b3, b4, b5) = (d[3], d[4], d[5]);
    let stick = |o: usize| -> (f32, f32) {
        let x = (d[o] as u16 | ((d[o + 1] as u16 & 0x0F) << 8)) as f32;
        let y = ((d[o + 1] >> 4) as u16 | ((d[o + 2] as u16) << 4)) as f32;
        (((x - 2048.0) / 1400.0).clamp(-1.0, 1.0), ((y - 2048.0) / 1400.0).clamp(-1.0, 1.0))
    };
    let to_u8 = |v: f32| (128.0 + v * 127.0).round().clamp(0.0, 255.0) as u8;
    let (lx, ly) = stick(6);
    let (rx, ry) = stick(9);
    let (up, dn, lf, rt) = (b5 & 0x02 != 0, b5 & 0x01 != 0, b5 & 0x08 != 0, b5 & 0x04 != 0);
    let hat: u8 = match (up, dn, lf, rt) {
        (true, false, false, false) => 0, (true, false, false, true) => 1,
        (false, false, false, true) => 2, (false, true, false, true) => 3,
        (false, true, false, false) => 4, (false, true, true, false) => 5,
        (false, false, true, false) => 6, (true, false, true, false) => 7,
        _ => 8,
    };
    let mut f0 = hat;
    if b3 & 0x01 != 0 { f0 |= 0x10; }
    if b3 & 0x04 != 0 { f0 |= 0x20; }
    if b3 & 0x08 != 0 { f0 |= 0x40; }
    if b3 & 0x02 != 0 { f0 |= 0x80; }
    let mut f1 = 0u8;
    for (on, bit) in [(b5 & 0x40, 0x01), (b3 & 0x40, 0x02), (b5 & 0x80, 0x04), (b3 & 0x80, 0x08),
                      (b4 & 0x01, 0x10), (b4 & 0x02, 0x20), (b4 & 0x08, 0x40), (b4 & 0x04, 0x80)] {
        if on != 0 { f1 |= bit; }
    }
    let mut f2 = 0u8;
    if b4 & 0x10 != 0 { f2 |= 0x01; }
    if b4 & 0x20 != 0 { f2 |= 0x02; }
    let gs = std::f32::consts::PI / 180.0 / 14.2842;
    let ac = 1.0 / 4096.0;
    let mut imu = [([0.0f32; 3], [0.0f32; 3]); 3];
    for k in 0..3 {
        let o = 13 + k * 12;
        let (ax, ay, az, gx, gy, gz) = (at(o), at(o + 2), at(o + 4), at(o + 6), at(o + 8), at(o + 10));
        imu[k] = ([-gy * gs, gz * gs, -gx * gs], [-ay * ac, az * ac, -ax * ac]);
    }
    let bb = d[2] >> 4;
    let pct = (((bb & 0x0E) as u32) * 100 / 8).min(100) as u8;
    Pad {
        lx: to_u8(lx), ly: to_u8(-ly), rx: to_u8(rx), ry: to_u8(-ry),
        l2: if b5 & 0x80 != 0 { 255 } else { 0 }, r2: if b3 & 0x80 != 0 { 255 } else { 0 },
        b: [f0, f1, f2], imu, n_imu: 3, bat: (pct, if bb & 1 != 0 { 1 } else { 0 }),
    }
}

fn fuse(up: &mut [f32; 3], w: [f32; 3], acc: [f32; 3], dt: f32, init: bool) {
    let mag = acc.iter().map(|a| a * a).sum::<f32>().sqrt();
    if init && mag > 0.5 { *up = acc.map(|a| a / mag); }
    let c = [up[1] * w[2] - up[2] * w[1], up[2] * w[0] - up[0] * w[2], up[0] * w[1] - up[1] * w[0]];
    for i in 0..3 { up[i] += c[i] * dt; }
    if (0.85..1.15).contains(&mag) {
        let k = dt / (0.5 + dt);
        for i in 0..3 { up[i] += k * (acc[i] / mag - up[i]); }
    }
    let len = up.iter().map(|a| a * a).sum::<f32>().sqrt().max(0.001);
    *up = up.map(|a| a / len);
}

fn switch_init(dev: &hidapi::HidDevice) -> bool {
    let wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
    let mut rb = [0u8; 128];
    let mut hs = [0u8; 64];
    hs[0] = 0x80;
    hs[1] = 0x02;
    let mut usb = false;
    for _ in 0..3 {
        if dev.write(&hs).is_err() { break; }
        for _ in 0..5 {
            if let Ok(n) = dev.read_timeout(&mut rb, 50) {
                if n >= 2 && rb[0] == 0x81 && rb[1] == 0x02 { usb = true; break; }
            }
        }
        if usb { break; }
    }
    if usb {
        let mut p = [0u8; 64];
        p[0] = 0x80;
        p[1] = 0x03;
        let _ = dev.write(&p);
        wait(30);
        let _ = dev.write(&hs);
        wait(30);
        p[1] = 0x04;
        let _ = dev.write(&p);
        wait(30);
    }
    let size = if usb { 64 } else { 49 };
    let mut counter = 0u8;
    for (sub, arg) in [(0x40u8, 0x01u8), (0x03, 0x30)] {
        let mut p = vec![0u8; size];
        p[0] = 0x01;
        p[1] = counter;
        counter = (counter + 1) & 0x0F;
        p[2..10].copy_from_slice(&[0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
        p[10] = sub;
        p[11] = arg;
        let _ = dev.write(&p);
        wait(50);
    }
    usb
}

fn supported(vid: u16, pid: u16) -> &'static str {
    match (vid, pid) {
        (0x054C, 0x0CE6 | 0x0DF2) => "compatible (DualSense)",
        (0x054C, 0x05C4 | 0x09CC) => "compatible (DualShock 4)",
        (0x057E, 0x2009) => "compatible, experimental (Switch Pro)",
        _ => "aún no compatible",
    }
}

fn scan_pads() -> String {
    let api = match hidapi::HidApi::new() { Ok(a) => a, Err(e) => return format!("Error al buscar: {e}") };
    let mut out = String::from("GyroWheel v0.7 · informe de mandos\n");
    let mut seen: Vec<(u16, u16)> = Vec::new();
    for d in api.device_list() {
        if d.usage_page() == 1 && matches!(d.usage(), 4 | 5) && !seen.contains(&(d.vendor_id(), d.product_id())) {
            seen.push((d.vendor_id(), d.product_id()));
            out += &format!("{:04X}:{:04X}  {}  ·  {}\n", d.vendor_id(), d.product_id(),
                d.product_string().unwrap_or("?"), supported(d.vendor_id(), d.product_id()));
        }
    }
    if seen.is_empty() { out += "No se encontró ningún mando conectado.\n"; }
    out
}

fn buttons(b: [u8; 3]) -> u16 {
    let mut x = [1u16, 9, 8, 10, 2, 6, 4, 5, 0].get((b[0] & 0x0F) as usize).copied().unwrap_or(0);
    for (byte, mask, out) in [
        (0, 0x10, 0x4000), (0, 0x20, 0x1000), (0, 0x40, 0x2000), (0, 0x80, 0x8000),
        (1, 0x01, 0x0100), (1, 0x02, 0x0200), (1, 0x10, 0x0020), (1, 0x20, 0x0010),
        (1, 0x40, 0x0040), (1, 0x80, 0x0080), (2, 0x01, 0x0400),
    ] {
        if b[byte] & mask != 0 { x |= out; }
    }
    x
}

fn axis(v: u8) -> i16 { ((v as i32 - 128) * 258).clamp(-32768, 32767) as i16 }

fn trigger(v: u8, dead: f32) -> u8 {
    let n = (v as f32 / 255.0 - dead) / (1.0 - dead);
    (n.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn curve(angle: f32, s: &Settings) -> f32 {
    let half = s.range / 2.0;
    let a = (angle.abs() - s.deadzone).max(0.0) / (half - s.deadzone).max(1.0);
    if a <= 0.0 { return 0.0; }
    let y = (a * s.sens).min(1.0).powf(s.gamma);
    let y = (s.antidead + y * (1.0 - s.antidead)).min(s.max_out);
    y * angle.signum() * if s.invert { -1.0 } else { 1.0 }
}

fn light_color(s: &Settings, l2: u8) -> [u8; 3] {
    let mut c = s.light_rgb.map(|v| v as f32);
    if s.light_brake {
        let t = ((l2 as f32 / 255.0) * 16.0).round() / 16.0;
        let red = [230.0, 0.0, 18.0];
        for i in 0..3 { c[i] += (red[i] - c[i]) * t; }
    }
    c.map(|v| (v * s.light_bright).round().clamp(0.0, 255.0) as u8)
}

const OFF_BLK: [u8; 11] = [0x05, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

fn trig_block(c: &TrigCfg) -> [u8; 11] {
    let mut b = [0u8; 11];
    let strength = (c.strength.round() as i32).clamp(1, 8) as u32;
    let zones_from = |start: u32| -> (u16, u32) {
        let (mut mask, mut v) = (0u16, 0u32);
        for z in start..=9 { mask |= 1 << z; v |= (strength - 1) << (3 * z); }
        (mask, v)
    };
    match c.mode {
        1 | 3 => {
            let (mask, v) = zones_from((c.start.round() as i32).clamp(0, 9) as u32);
            b[1..3].copy_from_slice(&mask.to_le_bytes());
            b[3..7].copy_from_slice(&v.to_le_bytes());
            if c.mode == 1 {
                b[0] = 0x21;
            } else {
                let f = (c.freq.round() as i32).clamp(0, 255) as u8;
                if f == 0 { return OFF_BLK; }
                b[0] = 0x26;
                b[9] = f;
            }
        }
        2 => {
            let st = (c.start.round() as i32).clamp(2, 7);
            let en = (c.end.round() as i32).clamp(st + 1, 8);
            let mask: u16 = (1 << st) | (1 << en);
            b[0] = 0x25;
            b[1..3].copy_from_slice(&mask.to_le_bytes());
            b[3] = (strength - 1) as u8;
        }
        _ => return OFF_BLK,
    }
    b
}

fn trig_blocks(s: &Settings) -> ([u8; 11], [u8; 11]) {
    (trig_block(&s.trig[1]), trig_block(&s.trig[0]))
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 { c = if c & 1 != 0 { (c >> 1) ^ 0xEDB8_8320 } else { c >> 1 }; }
    }
    !c
}

fn with_crc(mut b: Vec<u8>) -> Vec<u8> {
    let n = b.len() - 4;
    let mut d = vec![0xA2u8];
    d.extend_from_slice(&b[..n]);
    let crc = crc32(&d).to_le_bytes();
    b[n..].copy_from_slice(&crc);
    b
}

fn out_packet(ds5: bool, bt: bool, seq: u8, light: Option<([u8; 3], bool)>, trig: Option<([u8; 11], [u8; 11])>) -> Vec<u8> {
    if ds5 {
        let mut c = [0u8; 47];
        if let Some((rgb, first)) = light {
            c[1] |= 0x04;
            if first { c[38] |= 0x02; c[41] = 0x02; }
            c[44..47].copy_from_slice(&rgb);
        }
        if let Some((right, left)) = trig {
            c[0] |= 0x0C;
            c[10..21].copy_from_slice(&right);
            c[21..32].copy_from_slice(&left);
        }
        if !bt {
            let mut b = vec![0u8; 63];
            b[0] = 0x02;
            b[1..48].copy_from_slice(&c);
            b
        } else {
            let mut b = vec![0u8; 78];
            b[0] = 0x31;
            b[1] = (seq & 0x0F) << 4;
            b[2] = 0x10;
            b[3..50].copy_from_slice(&c);
            with_crc(b)
        }
    } else {
        let rgb = light.map(|l| l.0).unwrap_or([0; 3]);
        if !bt {
            let mut b = vec![0u8; 32];
            b[0] = 0x05;
            b[1] = 0x07;
            b[6..9].copy_from_slice(&rgb);
            b
        } else {
            let mut b = vec![0u8; 78];
            b[0] = 0x11;
            b[1] = 0xC0;
            b[3] = 0x07;
            b[8..11].copy_from_slice(&rgb);
            with_crc(b)
        }
    }
}

fn set_status(shared: &Mutex<Shared>, msg: impl Into<String>) {
    lock(&shared).status = msg.into();
}

fn clear_readouts(shared: &Mutex<Shared>) {
    let mut sh = lock(&shared);
    sh.hz = 0.0;
    sh.angle = 0.0;
    sh.out = 0.0;
    sh.l2 = 0;
    sh.r2 = 0;
    sh.btn = [0; 3];
    sh.sticks = [128; 4];
    sh.bat = None;
    sh.ds5 = false;
}

fn session(shared: &Mutex<Shared>, pid: u16, dev: hidapi::HidDevice) -> Result<(), Box<dyn std::error::Error>> {
    let ds5 = matches!(pid, 0x0CE6 | 0x0DF2);
    let sw = pid == 0x2009;
    let client = vigem_client::Client::connect()?;
    let mut x360 = vigem_client::Xbox360Wired::new(client, vigem_client::TargetId::XBOX360_WIRED);
    x360.plugin()?;
    x360.wait_ready()?;

    let sw_usb = if sw {
        switch_init(&dev)
    } else {
        let mut f = [0u8; 41];
        f[0] = 0x05;
        let _ = dev.get_feature_report(&mut f);
        false
    };

    let mut buf = [0u8; 128];
    let mut up = [0.0f32, 1.0, 0.0];
    let (mut filtered, mut mute_prev) = (0.0f32, false);
    let (mut total, mut prev) = (0.0f32, 0.0f32);
    let (mut pa, mut ps) = (2usize, 1.0f32);
    let mut first = true;
    let mut announced = false;
    let mut short = 0u32;
    let mut last = Instant::now();
    let (mut last_light, mut first_light, mut last_write) = (None::<[u8; 3]>, true, Instant::now());
    let mut seq = 0u8;
    let mut last_trig: Option<([u8; 11], [u8; 11])> = None;
    loop {
        let n = dev.read_timeout(&mut buf, 500).map_err(|_| "Mando desconectado")?;
        if n == 0 { return Err("Mando desconectado".into()); }
        let off = if sw {
            if n >= 49 && buf[0] == 0x30 { 0 } else {
                short += 1;
                if short > 600 { return Err("No se pudo activar el modo completo del mando".into()); }
                continue;
            }
        } else {
            match (ds5, buf[0]) {
                (_, 0x01) if n >= 64 => 0,
                (true, 0x31) if n >= 64 => 1,
                (false, 0x11) if n >= 64 => 2,
                _ => {
                    short += 1;
                    if short > 400 { return Err("No se pudo activar el modo completo por Bluetooth".into()); }
                    continue;
                }
            }
        };
        let p = if sw { parse_switch(&buf) } else { parse(&buf[off..], ds5) };
        let link_bt = if sw { !sw_usb } else { off != 0 };
        let dt = last.elapsed().as_secs_f32().clamp(0.0005, 0.05);
        last = Instant::now();

        let step = if p.n_imu > 1 { 0.005 } else { dt };
        for (g, a) in &p.imu[..p.n_imu] {
            fuse(&mut up, *g, *a, step, first);
        }

        let mut sh = lock(&shared);
        if !sh.active {
            drop(sh);
            if last_trig.is_some() {
                let _ = dev.write(&out_packet(ds5, off != 0, seq, None, Some((OFF_BLK, OFF_BLK))));
            }
            return Ok(());
        }
        if !announced {
            sh.status = format!("Mando conectado ({}){}", if link_bt { "Bluetooth" } else { "USB" }, if sw { " · Switch Pro, experimental" } else { "" });
            sh.hz = 0.0;
            announced = true;
            sh.ds5 = ds5;
        }
        let s = sh.s.clone();
        let mute = ds5 && p.b[2] & 0x04 != 0;
        if mute && !mute_prev { sh.gyro_off = !sh.gyro_off; }
        mute_prev = mute;

        if first || p.b[2] & 0x02 != 0 || sh.recenter {
            pa = if up[1].abs() > up[2].abs() { 1 } else { 2 };
            ps = if up[pa] >= 0.0 { 1.0 } else { -1.0 };
            prev = -up[0].atan2(ps * up[pa]).to_degrees();
            total = 0.0;
            filtered = 0.0;
            sh.recenter = false;
            first = false;
        }

        let wrapped = -up[0].atan2(ps * up[pa]).to_degrees();
        let mut d = wrapped - prev;
        if d > 180.0 { d -= 360.0; } else if d < -180.0 { d += 360.0; }
        total += d;
        prev = wrapped;

        let angle = total;
        if s.smooth > 0.0 {
            let cutoff = 1.0 + 30.0 * (1.0 - s.smooth) + (angle - filtered).abs() * 4.0;
            let tau = 1.0 / (std::f32::consts::TAU * cutoff);
            filtered += dt / (tau + dt) * (angle - filtered);
        } else {
            filtered = angle;
        }
        let out = curve(filtered, &s);
        let (l2, r2) = (trigger(p.l2, s.l2_dead), trigger(p.r2, s.r2_dead));
        let lx = if sh.gyro_off { axis(p.lx) } else { (out * 32767.0) as i16 };
        sh.angle = angle;
        sh.out = lx as f32 / 32767.0;
        sh.l2 = l2;
        sh.r2 = r2;
        sh.btn = p.b;
        sh.sticks = [p.lx, p.ly, p.rx, p.ry];
        sh.bat = Some(p.bat);
        sh.hz = sh.hz * 0.99 + 0.01 / dt;
        let light = if s.light_on { Some(light_color(&s, l2)) } else { None };
        let trig = if s.trig_on && ds5 { Some(trig_blocks(&s)) } else { None };
        drop(sh);

        x360.update(&vigem_client::XGamepad {
            buttons: vigem_client::XButtons { raw: buttons(p.b) },
            left_trigger: l2,
            right_trigger: r2,
            thumb_lx: lx,
            thumb_ly: axis(255 - p.ly),
            thumb_rx: axis(p.rx),
            thumb_ry: axis(255 - p.ry),
        })?;

        if light.is_none() && last_light.is_some() { last_light = None; first_light = true; }
        let light_due = light.is_some() && last_light != light;
        let trig_due = trig != last_trig;
        if !sw && (light_due || trig_due) && last_write.elapsed() > Duration::from_millis(if off == 0 { 50 } else { 100 }) {
            let tp = if trig_due { Some(trig.unwrap_or((OFF_BLK, OFF_BLK))) } else { None };
            let lp = if light_due { light.map(|c| (c, first_light)) } else { None };
            let _ = dev.write(&out_packet(ds5, off != 0, seq, lp, tp));
            seq = (seq + 1) & 0x0F;
            if light_due { first_light = false; last_light = light; }
            if trig_due { last_trig = trig; }
            last_write = Instant::now();
        }
    }
}

fn run(shared: &Mutex<Shared>) {
    let mut api = match hidapi::HidApi::new() {
        Ok(a) => a,
        Err(e) => { set_status(shared, e.to_string()); return; }
    };
    loop {
        if !lock(&shared).active { return; }
        let _ = api.refresh_devices();
        let found = api.device_list()
            .find(|d| (d.vendor_id() == 0x054C && [0x0CE6, 0x0DF2, 0x05C4, 0x09CC].contains(&d.product_id())) || (d.vendor_id() == 0x057E && d.product_id() == 0x2009))
            .map(|d| (d.product_id(), d.open_device(&api)));
        match found {
            None => {
                set_status(shared, "Esperando mando (USB o Bluetooth)...");
                std::thread::sleep(Duration::from_millis(500));
            }
            Some((_, Err(e))) => {
                set_status(shared, format!("No se pudo abrir el mando: {e}"));
                std::thread::sleep(Duration::from_secs(1));
            }
            Some((pid, Ok(dev))) => match session(shared, pid, dev) {
                Ok(()) => return,
                Err(e) => {
                    clear_readouts(shared);
                    set_status(shared, format!("{e}. Esperando mando..."));
                    std::thread::sleep(Duration::from_millis(500));
                }
            },
        }
    }
}

fn bold_font(size: f32) -> FontId { FontId::new(size, FontFamily::Name("bold".into())) }
fn bold(t: &str, size: f32) -> RichText { RichText::new(t).font(bold_font(size)) }

fn setup_style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("rj".into(), egui::FontData::from_static(include_bytes!("../assets/Rajdhani-SemiBold.ttf")));
    fonts.font_data.insert("rjb".into(), egui::FontData::from_static(include_bytes!("../assets/Rajdhani-Bold.ttf")));
    fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "rj".into());
    fonts.families.insert(FontFamily::Name("bold".into()), vec!["rjb".into(), "rj".into()]);
    ctx.set_fonts(fonts);

    ctx.style_mut(|st| {
        st.text_styles = [
            (TextStyle::Heading, bold_font(28.0)),
            (TextStyle::Body, FontId::proportional(17.0)),
            (TextStyle::Button, FontId::proportional(17.0)),
            (TextStyle::Small, FontId::proportional(14.0)),
            (TextStyle::Monospace, FontId::monospace(14.0)),
        ].into();
        st.spacing.item_spacing = vec2(8.0, 8.0);
        st.spacing.button_padding = vec2(14.0, 6.0);
        st.spacing.scroll = egui::style::ScrollStyle::solid();
        let v = &mut st.visuals;
        v.dark_mode = true;
        v.panel_fill = BG;
        v.window_fill = CARD;
        v.extreme_bg_color = Color32::from_rgb(8, 8, 11);
        v.selection.bg_fill = RED;
        v.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        let fill = Color32::from_rgb(30, 30, 38);
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.fg_stroke.color = TEXT;
            w.bg_stroke = Stroke::new(1.0_f32, LINE);
            w.rounding = Rounding::same(4.0);
        }
        v.widgets.inactive.bg_fill = fill;
        v.widgets.inactive.weak_bg_fill = fill;
        v.widgets.hovered.bg_fill = Color32::from_rgb(44, 44, 54);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(44, 44, 54);
        v.widgets.hovered.fg_stroke.color = YELLOW;
        v.widgets.active.fg_stroke.color = YELLOW;
    });
}

fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none()
        .fill(CARD)
        .stroke(Stroke::new(1.0_f32, LINE))
        .rounding(6.0)
        .inner_margin(Margin::same(14.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(bold(&title.to_uppercase(), 18.0).color(YELLOW));
            ui.add_space(4.0);
            add(ui);
        });
    ui.add_space(8.0);
}

fn sl(ui: &mut egui::Ui, label: &str, v: &mut f32, r: std::ops::RangeInclusive<f32>, dec: usize) {
    ui.label(RichText::new(label).color(MUTED));
    let w = ui.available_width();
    ui.horizontal(|ui| {
        ui.spacing_mut().slider_width = (w - 110.0).max(80.0);
        ui.add(egui::Slider::new(v, r.clone()).trailing_fill(true).show_value(false));
        num_box(ui, label, v, &r, dec);
    });
}

fn num_box(ui: &mut egui::Ui, label: &str, v: &mut f32, r: &std::ops::RangeInclusive<f32>, dec: usize) {
    let id = egui::Id::new(("num", label));
    let shown = format!("{:.*}", dec, *v);
    let focused = ui.memory(|m| m.has_focus(id));
    let mut text = if focused { ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or(shown) } else { shown };
    let resp = ui.add(egui::TextEdit::singleline(&mut text).id(id).desired_width(64.0));
    if resp.gained_focus() { ui.data_mut(|d| d.insert_temp(id, text.clone())); }
    if resp.changed() {
        ui.data_mut(|d| d.insert_temp(id, text.clone()));
        if let Ok(n) = text.trim().replace(',', ".").parse::<f32>() { *v = n.clamp(*r.start(), *r.end()); }
    }
    if resp.lost_focus() { ui.data_mut(|d| d.remove::<String>(id)); }
}

fn battery(ui: &mut egui::Ui, pct: u8, state: u8) {
    let col = if state != 0 || pct > 50 { GREEN } else if pct > 20 { YELLOW } else { RED };
    let txt = match state { 1 => format!("{pct}% · cargando"), 2 => "Cargada".to_string(), _ => format!("{pct}%") };
    ui.label(bold(&txt, 17.0).color(TEXT));
    let (r, _) = ui.allocate_exact_size(vec2(36.0, 16.0), Sense::hover());
    let body = Rect::from_min_size(r.min, vec2(32.0, 16.0));
    let p = ui.painter();
    p.rect_stroke(body, 3.0, Stroke::new(1.5_f32, MUTED));
    p.rect_filled(Rect::from_min_size(body.min + vec2(2.5, 2.5), vec2(27.0 * pct as f32 / 100.0, 11.0)), 2.0, col);
    p.rect_filled(Rect::from_min_size(pos2(r.right() - 3.0, r.center().y - 3.0), vec2(3.0, 6.0)), 1.0, MUTED);
}

fn meter(ui: &mut egui::Ui, label: &str, frac: f32, color: Color32, centered: bool, value: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(r, 4.0, Color32::from_rgb(8, 8, 11));
    let fill = if centered {
        let c = r.center().x;
        let x = c + frac.clamp(-1.0, 1.0) * r.width() / 2.0;
        Rect::from_x_y_ranges(c.min(x)..=c.max(x), r.y_range())
    } else {
        Rect::from_x_y_ranges(r.left()..=r.left() + r.width() * frac.clamp(0.0, 1.0), r.y_range())
    };
    p.rect_filled(fill, 4.0, color);
    if centered { p.line_segment([r.center_top(), r.center_bottom()], Stroke::new(1.0_f32, LINE)); }
    p.rect_stroke(r, 4.0, Stroke::new(1.0_f32, LINE));
    p.text(pos2(r.left() + 10.0, r.center().y), Align2::LEFT_CENTER, label, bold_font(16.0), Color32::WHITE);
    p.text(pos2(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, value, bold_font(16.0), Color32::WHITE);
}

fn draw_pad(ui: &mut egui::Ui, sh: &Shared) {
    let k = (ui.available_width() / 360.0).min(1.3);
    let (resp, painter) = ui.allocate_painter(vec2(360.0 * k, 210.0 * k), Sense::hover());
    let o = resp.rect.min.to_vec2();
    let pt = |x: f32, y: f32| pos2(x * k, y * k) + o;
    let sz = |w: f32, h: f32| vec2(w * k, h * k);
    let font = FontId::new(13.0 * k, FontFamily::Name("bold".into()));
    let on = YELLOW;
    let off = MUTED;
    let ink = |pressed: bool| if pressed { Color32::BLACK } else { off };

    let tri = |c: egui::Pos2, dir: egui::Vec2, s: f32, col: Color32| {
        let perp = vec2(-dir.y, dir.x);
        painter.add(Shape::closed_line(
            vec![c + dir * s * k, c - dir * s * 0.6 * k + perp * s * 0.8 * k, c - dir * s * 0.6 * k - perp * s * 0.8 * k],
            Stroke::new(1.6_f32, col),
        ));
    };
    let dpad = |c: egui::Pos2, dir: egui::Vec2, pressed: bool| {
        painter.circle(c, 11.0 * k, if pressed { on } else { Color32::TRANSPARENT }, Stroke::new(1.5_f32, off));
        tri(c, dir, 5.0, ink(pressed));
    };
    let face = |c: egui::Pos2, kind: u8, pressed: bool| {
        painter.circle(c, 13.0 * k, if pressed { on } else { Color32::TRANSPARENT }, Stroke::new(1.5_f32, off));
        let st = Stroke::new(1.8_f32, ink(pressed));
        let r = 5.0 * k;
        match kind {
            0 => tri(c + vec2(0.0, 1.0 * k), vec2(0.0, -1.0), 6.0, ink(pressed)),
            1 => {
                painter.line_segment([c + vec2(-r, -r), c + vec2(r, r)], st);
                painter.line_segment([c + vec2(-r, r), c + vec2(r, -r)], st);
            }
            2 => { painter.circle_stroke(c, r, st); }
            _ => { painter.rect_stroke(Rect::from_center_size(c, vec2(2.0 * r, 2.0 * r)), 0.0, st); }
        }
    };
    let bar = |r: Rect, v: f32, label: &str| {
        painter.rect_filled(r, 3.0, Color32::from_rgb(8, 8, 11));
        painter.rect_filled(Rect::from_min_size(r.min, vec2(r.width() * v, r.height())), 3.0, RED);
        painter.rect_stroke(r, 3.0, Stroke::new(1.5_f32, off));
        painter.text(r.center(), Align2::CENTER_CENTER, label, font.clone(), Color32::WHITE);
    };
    let flag = |r: Rect, pressed: bool, label: &str| {
        if pressed { painter.rect_filled(r, 3.0, on); }
        painter.rect_stroke(r, 3.0, Stroke::new(1.5_f32, off));
        painter.text(r.center(), Align2::CENTER_CENTER, label, font.clone(), ink(pressed));
    };
    let stick = |c: egui::Pos2, x: u8, y: u8, pressed: bool| {
        painter.circle_stroke(c, 28.0 * k, Stroke::new(1.5_f32, off));
        let d = vec2((x as f32 - 128.0) / 128.0, (y as f32 - 128.0) / 128.0) * 20.0 * k;
        painter.circle(c + d, 9.0 * k, if pressed { on } else { off }, Stroke::NONE);
    };

    let b = sh.btn;
    let hat = b[0] & 0x0F;
    let (up, right) = (matches!(hat, 0 | 1 | 7), matches!(hat, 1 | 2 | 3));
    let (down, left) = (matches!(hat, 3 | 4 | 5), matches!(hat, 5 | 6 | 7));

    bar(Rect::from_min_size(pt(30.0, 0.0), sz(70.0, 16.0)), sh.l2 as f32 / 255.0, "L2");
    bar(Rect::from_min_size(pt(260.0, 0.0), sz(70.0, 16.0)), sh.r2 as f32 / 255.0, "R2");
    flag(Rect::from_min_size(pt(30.0, 22.0), sz(70.0, 16.0)), b[1] & 0x01 != 0, "L1");
    flag(Rect::from_min_size(pt(260.0, 22.0), sz(70.0, 16.0)), b[1] & 0x02 != 0, "R1");

    dpad(pt(80.0, 68.0), vec2(0.0, -1.0), up);
    dpad(pt(80.0, 118.0), vec2(0.0, 1.0), down);
    dpad(pt(55.0, 93.0), vec2(-1.0, 0.0), left);
    dpad(pt(105.0, 93.0), vec2(1.0, 0.0), right);

    face(pt(280.0, 68.0), 0, b[0] & 0x80 != 0);
    face(pt(280.0, 118.0), 1, b[0] & 0x20 != 0);
    face(pt(255.0, 93.0), 3, b[0] & 0x10 != 0);
    face(pt(305.0, 93.0), 2, b[0] & 0x40 != 0);

    flag(Rect::from_center_size(pt(180.0, 62.0), sz(90.0, 45.0)), b[2] & 0x02 != 0, "Panel táctil");
    flag(Rect::from_center_size(pt(135.0, 102.0), sz(40.0, 16.0)), b[1] & 0x10 != 0, "Create");
    flag(Rect::from_center_size(pt(225.0, 102.0), sz(40.0, 16.0)), b[1] & 0x20 != 0, "Options");
    painter.circle(pt(180.0, 132.0), 11.0 * k, if b[2] & 0x01 != 0 { on } else { Color32::TRANSPARENT }, Stroke::new(1.5_f32, off));
    painter.text(pt(180.0, 132.0), Align2::CENTER_CENTER, "PS", font.clone(), ink(b[2] & 0x01 != 0));

    stick(pt(130.0, 178.0), sh.sticks[0], sh.sticks[1], b[1] & 0x40 != 0);
    stick(pt(230.0, 178.0), sh.sticks[2], sh.sticks[3], b[1] & 0x80 != 0);
}

#[derive(PartialEq, Clone, Copy)]
enum Tab { Giro, Zonas, Luz, Trig, Pads }

struct App { shared: Arc<Mutex<Shared>>, tab: Tab, msg: String, scan: String }

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut sh = lock(&self.shared).clone();
        let (active0, gyro0) = (sh.active, sh.gyro_off);
        let mut recenter = false;
        if self.tab == Tab::Trig && !sh.ds5 { self.tab = Tab::Giro; }

        egui::TopBottomPanel::top("top")
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(18.0, 14.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(bold("GYRO", 32.0).color(RED));
                    ui.label(bold("WHEEL", 32.0).color(Color32::WHITE));
                    ui.label(RichText::new("v0.7").color(MUTED).size(14.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(bold("RECENTRAR", 18.0)).min_size(vec2(120.0, 34.0))).clicked() {
                            recenter = true;
                        }
                        ui.add_space(8.0);
                        if let (Some((pct, state)), true) = (sh.bat, sh.status.starts_with("Mando conectado")) {
                            battery(ui, pct, state);
                        }
                    });
                });
            });

        egui::TopBottomPanel::bottom("bottom")
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin::symmetric(18.0, 10.0)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(bold("GUARDAR AJUSTES", 17.0)).min_size(vec2(160.0, 34.0))).clicked() {
                        let ok = save_settings(&sh.s);
                        self.msg = if ok { "Ajustes guardados" } else { "No se pudo guardar" }.into();
                    }
                    ui.label(RichText::new(self.msg.as_str()).color(GREEN));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (txt, fill, ink) = if sh.active { ("DETENER", RED, Color32::WHITE) } else { ("INICIAR", GREEN, Color32::BLACK) };
                        if ui.add(egui::Button::new(bold(txt, 18.0).color(ink)).fill(fill).min_size(vec2(120.0, 34.0))).clicked() {
                            sh.active = !sh.active;
                        }
                        let connected = sh.status.starts_with("Mando conectado");
                        let (col, text) = if connected {
                            (GREEN, format!("{}  ·  {:.0} Hz", sh.status, sh.hz))
                        } else if sh.active {
                            (YELLOW, sh.status.clone())
                        } else {
                            (MUTED, "Detenido".to_string())
                        };
                        ui.label(RichText::new(text).color(MUTED));
                        let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 5.0, col);
                    });
                });
            });

        egui::SidePanel::right("pad")
            .exact_width(440.0)
            .resizable(false)
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin { left: 6.0, right: 18.0, top: 8.0, bottom: 8.0 }))
            .show(ctx, |ui| {
                card(ui, "Mando", |ui| {
                    draw_pad(ui, &sh);
                    if !sh.active { ui.label(RichText::new("Pulsa INICIAR para ver el mando en vivo.").color(MUTED)); }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG).inner_margin(Margin { left: 18.0, right: 6.0, top: 8.0, bottom: 8.0 }))
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let mut tabs = vec![(Tab::Giro, "GIROSCOPIO"), (Tab::Zonas, "ZONAS MUERTAS"), (Tab::Luz, "PERSONALIZACIÓN")];
                    if sh.ds5 { tabs.push((Tab::Trig, "GATILLOS")); }
                    tabs.push((Tab::Pads, "MANDOS"));
                    ui.spacing_mut().button_padding = vec2(8.0, 4.0);
                    for (t, name) in tabs {
                        let sel = self.tab == t;
                        let r = ui.add(egui::Button::new(bold(name, 17.0).color(if sel { YELLOW } else { MUTED })).frame(false));
                        if sel {
                            let y = r.rect.bottom();
                            ui.painter().line_segment([pos2(r.rect.left(), y), pos2(r.rect.right(), y)], Stroke::new(3.0_f32, RED));
                        }
                        if r.clicked() { self.tab = t; }
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(6.0);
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                    Tab::Giro => {
                        card(ui, "En vivo", |ui| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("ÁNGULO").color(MUTED));
                                ui.label(bold(&format!("{:+.1}°", sh.angle), 34.0).color(YELLOW));
                            });
                            meter(ui, "VOLANTE", sh.out, ORANGE, true, &format!("{:+.0}%", sh.out * 100.0));
                            meter(ui, "FRENO (L2)", sh.l2 as f32 / 255.0, RED, false, &format!("{:.0}%", sh.l2 as f32 / 2.55));
                            meter(ui, "ACELERADOR (R2)", sh.r2 as f32 / 255.0, GREEN, false, &format!("{:.0}%", sh.r2 as f32 / 2.55));
                            ui.checkbox(&mut sh.gyro_off, "Usar el stick en vez del giro (botón Mute en PS5)");
                        });
                        card(ui, "Ajustes del giro", |ui| {
                            sl(ui, "Giro del mando de tope a tope (°)", &mut sh.s.range, 20.0..=900.0, 0);
                            sl(ui, "Sensibilidad", &mut sh.s.sens, 0.5..=3.0, 2);
                            sl(ui, "Linealidad (1 = lineal)", &mut sh.s.gamma, 0.5..=2.5, 2);
                            sl(ui, "Salida máxima", &mut sh.s.max_out, 0.5..=1.0, 2);
                            sl(ui, "Suavizado (0 = sin retraso)", &mut sh.s.smooth, 0.0..=1.0, 2);
                            ui.checkbox(&mut sh.s.invert, "Invertir dirección");
                        });
                    }
                    Tab::Zonas => {
                        card(ui, "Volante", |ui| {
                            sl(ui, "Zona muerta del giro (°)", &mut sh.s.deadzone, 0.0..=10.0, 1);
                            sl(ui, "Anti zona muerta del juego", &mut sh.s.antidead, 0.0..=0.3, 2);
                            ui.label(RichText::new("Sube la anti zona muerta si el juego ignora los giros pequeños.").color(MUTED).size(15.0));
                        });
                        card(ui, "Pedales", |ui| {
                            sl(ui, "Zona muerta L2 (freno)", &mut sh.s.l2_dead, 0.0..=0.3, 2);
                            sl(ui, "Zona muerta R2 (acelerador)", &mut sh.s.r2_dead, 0.0..=0.3, 2);
                        });
                    }
                    Tab::Trig => {
                        card(ui, "Gatillos adaptativos", |ui| {
                            ui.checkbox(&mut sh.s.trig_on, "Aplicar efectos a los gatillos");
                            ui.label(RichText::new("El recorrido se divide en 10 zonas: 0 = en reposo, 9 = al fondo. Al pulsar DETENER los gatillos vuelven a la normalidad. Evita dejar la fuerza al máximo mucho tiempo: los motores se calientan.").color(MUTED).size(15.0));
                            ui.label(RichText::new("Perfiles rápidos para L2 (freno):").color(MUTED));
                            ui.horizontal_wrapped(|ui| {
                                for (name, mode, start, strength, freq) in [
                                    ("Freno suave", 1u8, 1.0f32, 3.0f32, 30.0f32), ("Freno GT3", 1, 1.0, 6.0, 30.0),
                                    ("Freno duro", 1, 1.0, 8.0, 30.0), ("Aviso de bloqueo", 3, 7.0, 5.0, 40.0),
                                ] {
                                    if ui.button(name).clicked() {
                                        sh.s.trig[0] = TrigCfg { mode, start, end: 6.0, strength, freq };
                                        sh.s.trig_on = true;
                                    }
                                }
                            });
                        });
                        for (i, name) in [(0usize, "L2 · Freno"), (1, "R2 · Acelerador")] {
                            card(ui, name, |ui| {
                                let tag = if i == 0 { "L2" } else { "R2" };
                                let c = &mut sh.s.trig[i];
                                ui.horizontal(|ui| {
                                    for (m, t) in [(0u8, "Apagado"), (1, "Resistencia"), (2, "Clic"), (3, "Vibración")] {
                                        ui.selectable_value(&mut c.mode, m, t);
                                    }
                                });
                                match c.mode {
                                    1 => {
                                        sl(ui, &format!("{tag} · zona donde empieza"), &mut c.start, 0.0..=9.0, 0);
                                        sl(ui, &format!("{tag} · fuerza (1 a 8)"), &mut c.strength, 1.0..=8.0, 0);
                                    }
                                    2 => {
                                        c.start = c.start.clamp(2.0, 7.0);
                                        sl(ui, &format!("{tag} · zona de inicio del clic"), &mut c.start, 2.0..=7.0, 0);
                                        c.end = c.end.clamp(c.start + 1.0, 8.0);
                                        let lo = c.start + 1.0;
                                        sl(ui, &format!("{tag} · zona donde el clic suelta"), &mut c.end, lo..=8.0, 0);
                                        sl(ui, &format!("{tag} · fuerza (1 a 8)"), &mut c.strength, 1.0..=8.0, 0);
                                    }
                                    3 => {
                                        sl(ui, &format!("{tag} · zona donde empieza"), &mut c.start, 0.0..=9.0, 0);
                                        sl(ui, &format!("{tag} · intensidad (1 a 8)"), &mut c.strength, 1.0..=8.0, 0);
                                        sl(ui, &format!("{tag} · frecuencia (Hz)"), &mut c.freq, 1.0..=255.0, 0);
                                    }
                                    _ => {}
                                }
                            });
                        }
                    }
                    Tab::Pads => {
                        card(ui, "Mandos compatibles", |ui| {
                            ui.label("DualSense y DualSense Edge (PS5), por USB y Bluetooth");
                            ui.label("DualShock 4 (PS4), por USB y Bluetooth");
                            ui.label("Nintendo Switch Pro Controller (experimental, sin probar)");
                            ui.label(RichText::new("El Switch Pro tiene gatillos digitales (todo o nada): sirve para girar con el giroscopio, pero el freno no será analógico. La luz y los gatillos adaptativos son solo de PlayStation.").color(MUTED).size(15.0));
                        });
                        card(ui, "Detectar mandos conectados", |ui| {
                            ui.label(RichText::new("Conecta tu mando, pulsa Buscar y copia el informe para pedir su soporte.").color(MUTED).size(15.0));
                            if ui.button("Buscar mandos").clicked() { self.scan = scan_pads(); }
                            if !self.scan.is_empty() {
                                let mut txt = self.scan.as_str();
                                ui.add(egui::TextEdit::multiline(&mut txt).desired_width(f32::INFINITY).font(TextStyle::Monospace));
                                if ui.button("Copiar informe").clicked() { ui.ctx().copy_text(self.scan.clone()); }
                            }
                        });
                    }
                    Tab::Luz => {
                        card(ui, "Luz del mando", |ui| {
                            ui.checkbox(&mut sh.s.light_on, "Controlar la luz del mando");
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Color").color(MUTED));
                                egui::color_picker::color_edit_button_srgb(ui, &mut sh.s.light_rgb);
                            });
                            ui.horizontal(|ui| {
                                for (name, c) in [("Rojo", [230u8, 0, 18]), ("Naranja", [255, 140, 0]), ("Amarillo", [255, 199, 0]),
                                                  ("Verde", [16, 185, 129]), ("Morado", [139, 92, 246]), ("Azul", [63, 72, 181])] {
                                    let b = egui::Button::new("").fill(Color32::from_rgb(c[0], c[1], c[2])).min_size(vec2(38.0, 28.0));
                                    if ui.add(b).on_hover_text(name).clicked() { sh.s.light_rgb = c; sh.s.light_on = true; }
                                }
                            });
                            sl(ui, "Brillo", &mut sh.s.light_bright, 0.05..=1.0, 2);
                            ui.checkbox(&mut sh.s.light_brake, "Efecto freno: la luz se pone roja al apretar L2");
                            ui.label(RichText::new("La luz funciona por USB y por Bluetooth, en mandos PlayStation.").color(MUTED).size(15.0));
                        });
                    }
                });
            });

        {
            let mut g = lock(&self.shared);
            g.s = sh.s.clone();
            if sh.active != active0 { g.active = sh.active; }
            if sh.gyro_off != gyro0 { g.gyro_off = sh.gyro_off; }
            if recenter { g.recenter = true; }
        }
        ctx.request_repaint_after(Duration::from_millis(33));
    }
}

fn main() -> eframe::Result {
    let _instance = match acquire_lock() {
        Ok(l) => l,
        Err(()) => return Ok(()),
    };
    let s = load_settings();
    let shared = Arc::new(Mutex::new(Shared { s, status: "Detenido".into(), sticks: [128; 4], ..Default::default() }));
    let worker = shared.clone();
    std::thread::spawn(move || loop {
        if lock(&worker).active {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&worker)));
            if r.is_err() {
                lock(&worker).active = false;
            }
        }
        if !lock(&worker).active {
            clear_readouts(&worker);
            set_status(&worker, "Detenido");
        }
        std::thread::sleep(Duration::from_millis(100));
    });
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1020.0, 620.0])
            .with_min_inner_size([940.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native("GyroWheel", opts, Box::new(|cc| {
        setup_style(&cc.egui_ctx);
        Ok(Box::new(App { shared, tab: Tab::Giro, msg: String::new(), scan: String::new() }))
    }))
}
