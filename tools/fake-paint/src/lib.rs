//! NOVA's drawing (`src-tauri/src/control/draw`, `control/input`), unchanged, with a Paint of its
//! own around it: a window that takes the real mouse and shows what it drew as late as a slow PC
//! would. What a stroke, an undo or a lost click does there can be seen without Paint, and without
//! building all of NOVA.
//!
//! On Windows (or with Wine), hands off the mouse meanwhile:
//!     cargo run --release --manifest-path tools/fake-paint/Cargo.toml -- [out directory] [case …]
//! The drawing's own tests alone, on any system:
//!     cargo test --manifest-path tools/fake-paint/Cargo.toml --lib draw::
#![allow(dead_code)]

pub mod agent;
pub mod capture;
#[cfg(windows)]
pub mod window;

#[path = "../../../src-tauri/src/control"]
pub mod control {
    pub mod draw;
    pub mod input;

    use tauri::{AppHandle, Runtime};

    pub struct Done {
        pub text: String,
        pub image: Option<(String, String)>,
    }

    pub enum MouseAction {
        Drag,
    }

    pub fn may_click_at(_: i32, _: i32, _: MouseAction, _: &[crate::agent::pc::WindowInfo]) -> Result<String, String> {
        Err("only Paint here".into())
    }

    pub fn take_over<R: Runtime>(_: &AppHandle<R>) {}
}

/// There is no dock in the way here.
pub mod dock {
    pub struct Aside;

    pub fn step_aside() -> Aside {
        Aside
    }

    impl Aside {
        pub fn wait(&self) {}
    }
}

/// NOVA's log. Here it says what it would write.
pub mod faultlog {
    pub fn on() -> bool {
        std::env::var_os("NOVA_LOG").is_some()
    }

    pub fn note(what: &str, text: impl FnOnce() -> String) {
        if on() {
            println!("{what}  {}", text());
        }
    }

    pub fn nameless(text: &str) -> String {
        text.to_string()
    }
}

pub mod nova_live {
    pub fn on() -> bool {
        true
    }
}

pub mod shell {
    pub fn with_com<T>(_: bool, work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        work()
    }
}
