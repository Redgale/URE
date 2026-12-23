//! `/dev/dsp`: a sound for programs that know Linux's older interface, OSS (ADR 0046). The first write begins the sound, with what was asked for
//! until then; asking for something else ends it, and the next write begins another.
use crate::{Kernel, sound::Sound, wait::Waiters};
use std::{cell::{Cell, RefCell}, rc::Rc};
use usi::{DspAsk, DspState, Pid, Result, SoundControl, SoundFormat};

pub const PATH: &str = "/dev/dsp";

pub struct Dsp { pid: Pid, rate: Cell<u32>, channels: Cell<u32>, wide: Cell<bool>, parts: Cell<Option<(u32, u32)>>, paused: Cell<bool>, sound: RefCell<Option<Rc<Sound>>> }
impl Dsp {
    pub fn new(pid: Pid) -> Dsp { Dsp { pid, rate: Cell::new(8000), channels: Cell::new(1), wide: Cell::new(false), parts: Cell::default(), paused: Cell::default(), sound: RefCell::default() } }
    /// Bytes of a frame, as the program gives them.
    fn frame(&self) -> u32 { self.channels.get() * if self.wide.get() { 2 } else { 1 } }
    /// How large a part of the buffer is, and how many there are.
    fn buffer(&self) -> (u32, u32) {
        let second = self.rate.get() * self.frame();
        match self.parts.get() {
            // The page hears of a sound a little later than a sound card would: less than a tenth of a second would have gaps.
            Some((count, size)) => (size, count.max((second / 10).div_ceil(size))),
            None => { let size = (second / 16).next_power_of_two().max(256); (size, (second / 4).div_ceil(size).max(2)) }
        }
    }
    fn state(&self) -> DspState {
        let (part, parts) = self.buffer();
        let bytes = |frames: u64| frames * self.frame() as u64;
        let (queued, heard) = self.sound.borrow().as_ref().map_or((0, 0), |s| (bytes(s.queued()) as u32, bytes(s.heard())));
        DspState { rate: self.rate.get(), channels: self.channels.get(), wide: self.wide.get(), part, parts, queued, heard }
    }
    fn set<T: PartialEq + Copy>(&self, what: &Cell<T>, to: T) { if what.replace(to) != to { self.sound.take(); } }
    async fn control(&self, what: SoundControl) -> Result<()> { let s = self.sound.borrow().clone(); if let Some(s) = s { s.control(what).await?; } Ok(()) }
    pub async fn ask(&self, ask: DspAsk) -> Result<DspState> {
        match ask {
            DspAsk::State => {}
            DspAsk::Rate(r) => self.set(&self.rate, r.clamp(*usi::SOUND_RATES.start(), *usi::SOUND_RATES.end())),
            DspAsk::Channels(n) => self.set(&self.channels, n.clamp(1, usi::MAX_SOUND_CHANNELS)),
            DspAsk::Wide(w) => self.set(&self.wide, w),
            DspAsk::Parts { count, size } => self.set(&self.parts, Some((count.clamp(2, 1024), size.clamp(256, 65536).next_power_of_two()))),
            DspAsk::Drain => self.control(SoundControl::Drain).await?,
            DspAsk::Drop => self.control(SoundControl::Drop).await?,
            DspAsk::Pause(p) => if self.paused.replace(p) != p { self.control(SoundControl::Pause(p)).await?; },
        }
        Ok(self.state())
    }
    pub async fn write(&self, k: &Kernel, data: &[u8], now: bool) -> Result<usize> {
        let playing = self.sound.borrow().clone();
        let s = match playing {
            Some(s) => s,
            None => {
                let (part, parts) = self.buffer();
                let s = k.new_sound(self.pid, self.rate.get(), self.channels.get(), SoundFormat::S16, Some(part * parts / self.frame()))?;
                *self.sound.borrow_mut() = Some(s.clone());
                if self.paused.get() { s.control(SoundControl::Pause(true)).await?; }
                s
            }
        };
        if self.wide.get() { return s.write(data, now).await; }
        let wide: Vec<u8> = data.iter().flat_map(|b| ((*b as i16 - 128) << 8).to_le_bytes()).collect();
        Ok(s.write(&wide, now).await? / 2)
    }
    pub fn writable(&self) -> bool { self.sound.borrow().as_ref().is_none_or(|s| s.writable()) }
    pub fn changed(&self, f: impl FnOnce(&Waiters)) { if let Some(s) = &*self.sound.borrow() { f(&s.changed); } }
}
