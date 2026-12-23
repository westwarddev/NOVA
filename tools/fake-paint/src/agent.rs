//! What NOVA knows about other programs' windows: here there is only the one of `window`.

pub mod tools {
    use serde_json::Value;
    use tauri::{AppHandle, Runtime};

    pub enum Action {
        OpenApp { name: String },
    }

    pub struct Prepared {
        pub action: Action,
    }

    pub fn prepare<R: Runtime>(_: &AppHandle<R>, _: &str, _: &Value) -> Result<Prepared, String> {
        Err("nothing is opened here".into())
    }

    pub fn execute<R: Runtime>(_: &AppHandle<R>, _: &Action) -> Result<(), String> {
        Err("nothing is opened here".into())
    }
}

pub mod pc {
    use std::time::Duration;

    #[derive(Debug, Clone, PartialEq)]
    pub struct Target {
        pub hwnd: isize,
        pub pid: u32,
        pub label: String,
    }

    #[derive(Debug, Clone)]
    pub struct WindowInfo {
        pub hwnd: isize,
        pub title: String,
        pub process: String,
        pub pid: u32,
        pub app_pid: u32,
        pub hung: bool,
        pub minimized: bool,
        pub foreground: bool,
    }

    pub enum WindowVerb {
        Focus,
        Maximize,
    }

    pub struct Combo(pub String);

    pub struct Control {
        pub kind: &'static str,
        pub name: String,
        pub id: String,
        pub rect: (i32, i32, i32, i32),
        /// What it does (`window::act`).
        pub act: usize,
    }

    impl Control {
        pub fn press(&self) -> Result<(), String> {
            act(self.act, 0.0)
        }

        pub fn switch_on(&self) -> Result<(), String> {
            act(self.act, 0.0)
        }

        pub fn set(&self, to: f64) -> Result<(), String> {
            act(self.act, to)
        }

        pub fn place(&self) -> Option<(i32, i32, i32, i32)> {
            Some(self.rect)
        }
    }

    pub fn is_dialog(_: isize) -> bool {
        false
    }

    pub fn open_windows() -> Vec<WindowInfo> {
        windows()
    }

    pub fn pick_window(_: &[WindowInfo], _: &str) -> Result<Target, String> {
        Err("only Paint here".into())
    }

    pub fn window_action(_: &Target, _: WindowVerb) -> Result<(), String> {
        Ok(())
    }

    pub fn parse_combo(keys: &str) -> Result<Combo, String> {
        Ok(Combo(keys.into()))
    }

    pub fn press_combo(combo: &Combo) -> Result<(), String> {
        keys(&combo.0);
        Ok(())
    }

    pub fn send_input(_: &Target, combos: &[Combo], _: u32, _: Option<&str>) -> Result<u32, String> {
        combos.iter().for_each(|combo| keys(&combo.0));
        std::thread::sleep(Duration::from_millis(60));
        Ok(0)
    }

    #[cfg(windows)]
    use crate::window::{act, keys};

    #[cfg(windows)]
    pub fn controls(_: &Target, _: Duration) -> Result<Vec<Control>, String> {
        Ok(crate::window::controls())
    }

    #[cfg(windows)]
    pub fn windows() -> Vec<WindowInfo> {
        let pid = std::process::id();
        vec![WindowInfo { hwnd: crate::window::hwnd(), title: "Unbenannt - Paint".into(), process: "mspaint".into(), pid, app_pid: pid, hung: false, minimized: false, foreground: true }]
    }

    #[cfg(not(windows))]
    fn act(_: usize, _: f64) -> Result<(), String> {
        Err("no window here".into())
    }

    #[cfg(not(windows))]
    fn keys(_: &str) {}

    #[cfg(not(windows))]
    pub fn controls(_: &Target, _: Duration) -> Result<Vec<Control>, String> {
        Err("no window here".into())
    }

    #[cfg(not(windows))]
    pub fn windows() -> Vec<WindowInfo> {
        Vec::new()
    }
}
