//! Programs' sound on the page (ADR 0026). Each sound has its own `AudioContext`; each piece of PCM becomes a buffer that starts
//! where the last one ends, and tells the kernel when it has been heard, which is what lets the program write more.
use super::Desktop;
use crate::{client::Client, dom, js, proto::{SoundMsg, ToKernel}};
use js_sys::Uint8Array;
use std::{cell::{Cell, RefCell}, collections::HashMap, rc::{Rc, Weak}};
use usi::SoundFormat;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{AudioBufferSourceNode, AudioContext, AudioContextState, AudioScheduledSourceNode};

/// How far after the clock a piece starts when nothing is playing, so that its beginning is not cut off.
const LEAD: f64 = 0.03;
/// A piece the browser has not played this long after its end counts as heard anyway: the browser is waiting for the user to
/// touch the page before it makes a sound, and programs must not stop meanwhile.
const GRACE_MS: f64 = 500.0;

type All = Rc<RefCell<HashMap<u32, Rc<Player>>>>;
/** No node: the page could not play it, and only its length counts. */
struct Piece { node: Option<AudioBufferSourceNode>, frames: u64, heard: Rc<Cell<bool>> }
fn stop(n: &AudioBufferSourceNode) { let _ = AsRef::<AudioScheduledSourceNode>::as_ref(n).stop(); }
struct Player {
    id: u32, /** None where the browser cannot make sound: pieces then only take their time. */ ctx: Option<AudioContext>, rate: u32, channels: u32, format: SoundFormat, client: Rc<Client>, all: Weak<RefCell<HashMap<u32, Rc<Player>>>>,
    /** When the last piece ends, on the context's clock. */ next: Cell<f64>, generation: Cell<u32>, paused: Cell<bool>, closing: Cell<bool>,
    pieces: RefCell<HashMap<u64, Piece>>, next_piece: Cell<u64>,
}

pub fn listen(desk: &Rc<Desktop>) {
    let all = All::default();
    let (a, client, d) = (all.clone(), desk.client.clone(), Rc::downgrade(desk));
    desk.client.on_sound(move |id, change, pcm| {
        match change {
            SoundMsg::Open { rate, channels, format, .. } => {
                let ctx = AudioContext::new().map_err(|e| if let Some(d) = d.upgrade() { d.notify(&format!("A program's sound cannot be played: {}", js::describe(&e)), false) }).ok();
                a.borrow_mut().insert(id, Rc::new(Player { id, ctx, rate, channels, format, client: client.clone(), all: Rc::downgrade(&a), next: Cell::default(), generation: Cell::default(), paused: Cell::default(), closing: Cell::default(), pieces: RefCell::default(), next_piece: Cell::default() }));
            }
            change => { let p = a.borrow().get(&id).cloned(); if let Some(p) = p { p.change(change, pcm); } }
        }
    });
    // Browsers start sound only after the user has touched the page.
    let resume = Closure::<dyn Fn()>::new(move || for p in all.borrow().values() { if let Some(c) = &p.ctx && !p.paused.get() && c.state() != AudioContextState::Running { let _ = c.resume(); } });
    for e in ["pointerdown", "keydown"] { dom::window().add_event_listener_with_callback_and_bool(e, resume.as_ref().unchecked_ref(), true).ok(); }
    resume.forget();
}

impl Player {
    fn change(self: &Rc<Self>, change: SoundMsg, pcm: JsValue) {
        match change {
            SoundMsg::Play { generation } if generation == self.generation.get() => { if let Ok(pcm) = pcm.dyn_into::<Uint8Array>() { self.play(&pcm.to_vec()) } }
            SoundMsg::Play { .. } | SoundMsg::Open { .. } => {}
            SoundMsg::Pause(p) => { self.paused.set(p); if let Some(c) = &self.ctx { let _ = if p { c.suspend() } else { c.resume() }; } }
            SoundMsg::Drop { generation } => {
                self.generation.set(generation);
                for (_, p) in self.pieces.borrow_mut().drain() { p.heard.set(true); if let Some(n) = &p.node { stop(n); } }
                self.next.set(0.0);
            }
            SoundMsg::Close => { self.closing.set(true); self.end_if_done(); }
        }
    }
    fn play(self: &Rc<Self>, bytes: &[u8]) {
        let size = self.format.bytes() as usize;
        let (channels, frames) = (self.channels as usize, bytes.len() / (self.channels as usize * size));
        if frames == 0 { return; }
        let sample = |i: usize| { let b = &bytes[i * size..(i + 1) * size]; match self.format { SoundFormat::S16 => f32::from(i16::from_le_bytes([b[0], b[1]])) / 32768.0, SoundFormat::F32 => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) } };
        let (key, heard) = (self.next_piece.replace(self.next_piece.get() + 1), Rc::new(Cell::new(false)));
        let me = Rc::downgrade(self);
        let made = self.ctx.as_ref().and_then(|ctx| (|| -> Result<AudioBufferSourceNode, JsValue> {
            let buffer = ctx.create_buffer(self.channels, frames as u32, self.rate as f32)?;
            for c in 0..channels { let v: Vec<f32> = (0..frames).map(|f| sample(f * channels + c)).collect(); buffer.copy_to_channel(&v, c as i32)?; }
            let node = ctx.create_buffer_source()?;
            node.set_buffer(Some(&buffer));
            node.connect_with_audio_node(&ctx.destination())?;
            let s: &AudioScheduledSourceNode = node.as_ref();
            s.set_onended(Some(Closure::once_into_js(move || if let Some(p) = me.upgrade() { p.heard(key) }).unchecked_ref()));
            Ok(node)
        })().ok());
        // The page's clock, or the time since the page started where there is no sound.
        let now = self.ctx.as_ref().map_or_else(|| js::performance_now() / 1000.0, |c| c.current_time());
        let at = self.next.get().max(now + LEAD);
        self.next.set(at + frames as f64 / self.rate as f64);
        let node = made.filter(|n| AsRef::<AudioScheduledSourceNode>::as_ref(n).start_with_when(at).is_ok());
        let playing = node.is_some();
        self.pieces.borrow_mut().insert(key, Piece { node, frames: frames as u64, heard });
        let me = Rc::downgrade(self);
        js::after((self.next.get() - now) * 1000.0 + if playing { GRACE_MS } else { 0.0 }, move || if let Some(p) = me.upgrade() && !p.paused.get() && p.ctx.as_ref().is_none_or(|c| c.state() != AudioContextState::Running) {
            let node = p.pieces.borrow().get(&key).and_then(|piece| piece.node.clone());
            p.heard(key);
            if let Some(n) = node { stop(&n); }
        });
    }
    /// A piece has ended, or was never going to be played.
    fn heard(&self, key: u64) {
        let piece = self.pieces.borrow_mut().remove(&key);
        if let Some(p) = piece && !p.heard.replace(true) { self.tell(p.frames); }
        self.end_if_done();
    }
    fn tell(&self, frames: u64) { self.client.tell(ToKernel::SoundPlayed { sound: self.id, generation: self.generation.get(), frames }); }
    /// A closed sound goes once what was written has been heard.
    fn end_if_done(&self) {
        if !self.closing.get() || !self.pieces.borrow().is_empty() { return; }
        if let Some(c) = &self.ctx { let _ = c.close(); }
        if let Some(all) = self.all.upgrade() { all.borrow_mut().remove(&self.id); }
    }
}
