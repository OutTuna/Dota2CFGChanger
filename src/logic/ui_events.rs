use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

pub static DIRTY: AtomicBool = AtomicBool::new(true);
static WAKE: Mutex<Option<Box<dyn Fn() + Send>>> = Mutex::new(None);

pub fn set_wake(callback: Option<Box<dyn Fn() + Send>>) {
    *WAKE.lock().unwrap() = callback;
}

pub fn request_redraw() {
    if DIRTY.swap(true, Ordering::SeqCst) {
        return;
    }
    if let Some(wake) = WAKE.lock().unwrap().as_ref() {
        wake();
    }
}
