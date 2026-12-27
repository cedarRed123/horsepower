//! Windows' Task Scheduler. Needs COM on the calling thread.

use windows::core::{Result, BSTR};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::TaskScheduler::{
    IRegisteredTask, ITaskFolder, ITaskService, TaskScheduler, TASK_ENUM_HIDDEN,
};
use windows::Win32::System::Variant::VARIANT;

fn folder() -> Result<ITaskFolder> {
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        let none = VARIANT::default();
        service.Connect(&none, &none, &none, &none)?;
        service.GetFolder(&BSTR::from(r"\"))
    }
}

pub fn find(name: &str) -> Result<IRegisteredTask> {
    unsafe { folder()?.GetTask(&BSTR::from(name)) }
}

/// The names of the tasks that start with one of `prefixes`.
pub fn named(prefixes: &[&str]) -> Result<Vec<String>> {
    let mut names = Vec::new();
    unsafe {
        let tasks = folder()?.GetTasks(TASK_ENUM_HIDDEN.0)?;
        for index in 1..=tasks.Count()? {
            let name = tasks.get_Item(&VARIANT::from(index))?.Name()?.to_string();
            if prefixes.iter().any(|prefix| name.starts_with(prefix)) {
                names.push(name);
            }
        }
    }
    Ok(names)
}

pub fn enabled(name: &str) -> Result<bool> {
    unsafe { find(name)?.Enabled().map(bool::from) }
}

pub fn enable(name: &str, on: bool) -> Result<()> {
    unsafe { find(name)?.SetEnabled(on.into()) }
}

pub fn stop(name: &str) -> Result<()> {
    unsafe { find(name)?.Stop(0) }
}
