//! Протокол синхронизации v3: записи, LWW, DTO API v1, формы IPC S1
//! (спека S1 §3, §6, §11).
pub mod ipc;
pub mod proto;
pub mod record;
pub mod title;

pub use proto::*;
pub use record::*;
