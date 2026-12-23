//! Experimental voice sessions are a Mac feature (WebRTC + AVAudioEngine + bundled libopus). On iOS
//! they are compiled out; this stub keeps the shared UI and prompt types compiling.

use rune::{El, Tx};

use crate::App;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Via {
    Console,
    OpenAi,
    Server,
}

#[derive(Default)]
pub struct Voice;

impl App {
    pub fn voice_key_entered(&mut self, _via: Via, _key: &str, _tx: &mut Tx) {}
    pub fn voice_quit(&mut self) {}
}

pub mod ui {
    use super::*;

    pub fn bar(_app: &App, _x0: f32, _w: f32, _top: f32) -> Option<El> {
        None
    }

    pub fn demo(_app: &mut App, _state: &str) {}
}

pub mod selftest {
    pub fn run(_args: &[String]) -> i32 {
        0
    }
}
