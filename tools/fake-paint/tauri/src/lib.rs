//! As much of Tauri as `control/draw` and `control/input` name, and nothing behind it.

pub trait Runtime: Send + Sync + 'static {}

pub struct Wry;

impl Runtime for Wry {}

pub struct AppHandle<R: Runtime>(std::marker::PhantomData<R>);

impl<R: Runtime> Clone for AppHandle<R> {
    fn clone(&self) -> Self {
        AppHandle(std::marker::PhantomData)
    }
}

pub fn app() -> AppHandle<Wry> {
    AppHandle(std::marker::PhantomData)
}
