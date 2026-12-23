//! A program's sound (ADR 0026): the kernel counts what was sent to the page and what the page has played, and writes wait for room.
use crate::{Host, SoundChange, wait::Waiters};
use std::{cell::{Cell, RefCell}, rc::Rc};
use usi::{Code, Error, Pid, Result, SoundControl, SoundFormat};

pub struct Sound {
    pub id: u32, pub pid: Pid, frame: usize, /** Frames that may wait to be heard: a quarter of a second, if nothing else was asked for. */ ahead: u64,
    sent: Cell<u64>, played: Cell<u64>, /** The start of a frame whose end has not come yet. */ carry: RefCell<Vec<u8>>,
    /** Counts start again at each drop; the page's reports name the count they belong to. */ generation: Cell<u32>,
    pub changed: Waiters, host: Rc<dyn Host>,
}
impl Sound {
    pub fn open(id: u32, pid: Pid, rate: u32, channels: u32, format: SoundFormat, ahead: Option<u32>, host: Rc<dyn Host>) -> Result<Rc<Sound>> {
        if !usi::SOUND_RATES.contains(&rate) { return Err(Error::new(Code::EINVAL, format!("a sound cannot have {rate} frames a second"))); }
        if !(1..=usi::MAX_SOUND_CHANNELS).contains(&channels) { return Err(Error::new(Code::EINVAL, format!("a sound cannot have {channels} channels"))); }
        host.sound(id, SoundChange::Open { pid, rate, channels, format });
        Ok(Rc::new(Sound { id, pid, frame: (channels * format.bytes()) as usize, ahead: ahead.unwrap_or(rate / 4) as u64, sent: Cell::default(), played: Cell::default(), carry: RefCell::default(), generation: Cell::default(), changed: Waiters::default(), host }))
    }
    pub fn heard(&self) -> u64 { self.played.get() }
    pub fn queued(&self) -> u64 { self.sent.get() - self.played.get() }
    fn room(&self) -> u64 { self.ahead.saturating_sub(self.queued()) }
    pub fn writable(&self) -> bool { self.room() > 0 }
    /// Sends what fits and says how many of `data`'s bytes that was. Waits for room unless `now`.
    pub async fn write(&self, data: &[u8], now: bool) -> Result<usize> {
        let whole = (self.carry.borrow().len() + data.len()) / self.frame;
        if whole > 0 {
            if now && !self.writable() { return Err(Code::EAGAIN.into()); }
            self.changed.until(|| self.writable().then_some(())).await;
        }
        let mut carry = self.carry.borrow_mut();
        let frames = whole.min(self.room() as usize);
        if frames < whole {
            // Only part fits: the rest stays with the program.
            let taken = frames * self.frame - carry.len();
            let pcm = [&carry[..], &data[..taken]].concat();
            carry.clear();
            self.send(pcm, frames);
            return Ok(taken);
        }
        let mut pcm = std::mem::take(&mut *carry);
        pcm.extend_from_slice(data);
        let rest = pcm.split_off(frames * self.frame);
        *carry = rest;
        if frames > 0 { self.send(pcm, frames); }
        Ok(data.len())
    }
    fn send(&self, pcm: Vec<u8>, frames: usize) {
        self.sent.set(self.sent.get() + frames as u64);
        self.host.sound(self.id, SoundChange::Play { generation: self.generation.get(), pcm });
    }
    /// The page has played this many frames.
    pub fn played(&self, generation: u32, frames: u64) {
        if generation != self.generation.get() { return; }
        self.played.set((self.played.get() + frames).min(self.sent.get()));
        self.changed.wake();
    }
    pub async fn control(&self, what: SoundControl) -> Result<u64> {
        match what {
            SoundControl::Queued => return Ok(self.queued()),
            SoundControl::Drain => self.changed.until(|| (self.queued() == 0).then_some(())).await,
            SoundControl::Drop => {
                self.generation.set(self.generation.get() + 1);
                self.played.set(self.sent.get());
                self.carry.borrow_mut().clear();
                self.host.sound(self.id, SoundChange::Drop { generation: self.generation.get() });
                self.changed.wake();
            }
            SoundControl::Pause(p) => self.host.sound(self.id, SoundChange::Pause(p)),
        }
        Ok(0)
    }
}
impl Drop for Sound { fn drop(&mut self) { self.host.sound(self.id, SoundChange::Close); } }
