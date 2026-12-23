//! Transient status banner (port of `StatusService`); messages auto-clear.

use dioxus::prelude::*;
use gloo_timers::future::TimeoutFuture;

const AUTO_CLEAR_MS: u32 = 5000;

/// Mirrors the Angular `StatusType`; not every level has a producer yet.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusType {
    Info,
    Warning,
    Error,
}

impl StatusType {
    pub fn class(self) -> &'static str {
        match self {
            StatusType::Info => "status-banner--info",
            StatusType::Warning => "status-banner--warning",
            StatusType::Error => "status-banner--error",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusMsg {
    pub kind: StatusType,
    pub text: String,
    serial: u64,
}

pub static STATUS: GlobalSignal<Option<StatusMsg>> = Signal::global(|| None);

static SERIAL: GlobalSignal<u64> = Signal::global(|| 0);

pub fn show(kind: StatusType, text: impl Into<String>) {
    let serial = {
        let mut s = SERIAL.write();
        *s += 1;
        *s
    };
    *STATUS.write() = Some(StatusMsg {
        kind,
        text: text.into(),
        serial,
    });
    spawn(async move {
        TimeoutFuture::new(AUTO_CLEAR_MS).await;
        let mut status = STATUS.write();
        if status.as_ref().is_some_and(|m| m.serial == serial) {
            *status = None;
        }
    });
}
