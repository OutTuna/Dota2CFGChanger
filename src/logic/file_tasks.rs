use crate::logic::app::{DATA, SCANNING, app_status_changed};
use crate::logic::ui_events;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

pub type FileTaskCompletion = Option<Box<dyn FnOnce() + Send>>;

static WORKER: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
static BUSY: AtomicBool = AtomicBool::new(false);
static STOPPING: AtomicBool = AtomicBool::new(false);
static READY: AtomicBool = AtomicBool::new(false);
static COMPLETION: Mutex<FileTaskCompletion> = Mutex::new(None);

fn failed(detail: String) -> FileTaskCompletion {
    Some(Box::new(move || {
        let mut data = DATA.lock().unwrap();
        data.status_msg = "error".to_string();
        data.status_detail = detail;
        app_status_changed();
    }))
}

fn join_worker() {
    let worker = WORKER.lock().unwrap().take();
    if let Some(worker) = worker {
        let _ = worker.join();
    }
}

pub fn file_tasks_start(task: impl FnOnce() -> FileTaskCompletion + Send + 'static) -> bool {
    if STOPPING.load(Ordering::SeqCst) || SCANNING.load(Ordering::SeqCst) || BUSY.swap(true, Ordering::SeqCst)
    {
        return false;
    }
    join_worker();
    let spawned = thread::Builder::new().spawn(move || {
        let result = catch_unwind(AssertUnwindSafe(task)).unwrap_or_else(|panic| {
            let detail = panic
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| panic.downcast_ref::<&str>().map(|text| text.to_string()))
                .unwrap_or_else(|| "Background file operation failed".to_string());
            failed(detail)
        });
        *COMPLETION.lock().unwrap() = result;
        READY.store(true, Ordering::SeqCst);
        ui_events::request_redraw();
    });
    match spawned {
        Ok(worker) => {
            *WORKER.lock().unwrap() = Some(worker);
            true
        }
        Err(error) => {
            BUSY.store(false, Ordering::SeqCst);
            if let Some(report) = failed(error.to_string()) {
                report();
            }
            false
        }
    }
}

pub fn file_tasks_busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

pub fn file_tasks_poll() {
    if !READY.swap(false, Ordering::SeqCst) {
        return;
    }
    let result = COMPLETION.lock().unwrap().take();
    BUSY.store(false, Ordering::SeqCst);
    if let Some(completion) = result {
        completion();
    }
    ui_events::request_redraw();
}

pub fn file_tasks_request_stop() {
    STOPPING.store(true, Ordering::SeqCst);
}

pub fn file_tasks_shutdown() {
    file_tasks_request_stop();
    join_worker();
    file_tasks_poll();
}
