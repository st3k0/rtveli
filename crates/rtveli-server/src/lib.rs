//! Rtveli on a server: the core on its own thread ([`engine`]) behind an HTTP and WebSocket API
//! with a web client ([`api`]). The `rtveli-server` binary wraps this; tests and other crates
//! (the remote client's) run it in-process, and the desktop app serves its own core to phones
//! nearby with it ([`Engine::hosted`], [`api::router_nearby`], [`serve`]).

pub mod api;
pub mod engine;
pub mod limits;
pub mod render;
pub mod serve;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use crate::api::router;
pub use crate::engine::{Engine, Host};
pub use crate::serve::{Serving, serve};
