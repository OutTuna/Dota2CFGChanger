pub type FileTaskCompletion = Option<Box<dyn FnOnce() + Send>>;

pub fn file_tasks_start(task: impl FnOnce() -> FileTaskCompletion + Send + 'static) -> bool {
    let _ = task;
    todo!()
}

pub fn file_tasks_busy() -> bool {
    todo!()
}

pub fn file_tasks_poll() {
    todo!()
}

pub fn file_tasks_request_stop() {
    todo!()
}

pub fn file_tasks_shutdown() {
    todo!()
}
