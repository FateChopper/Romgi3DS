//! Romgi's two display roles share navigation, downloads, and input.
//! Each native window has its own EGL context, renderer and swap cadence.
#[cfg(target_os = "android")]
mod android;
mod art;
#[cfg(any(target_os = "android", test))]
mod audio;
mod backend;
#[cfg(not(target_os = "android"))]
pub mod capture;
#[cfg(target_os = "android")]
mod export;
mod graphics;
mod model;
mod symbols;
mod view;
