//! Romgi3Ds' two display roles share navigation, downloads, and input.
//! Each native window has its own EGL context, renderer and swap cadence.
#[cfg(target_os = "android")]
mod android;
mod art;
#[cfg(any(target_os = "android", test))]
mod audio;
mod backend;
#[cfg(not(target_os = "android"))]
pub mod capture;
#[cfg(any(test, target_os = "android"))]
mod display;
#[cfg(target_os = "android")]
mod export;
mod graphics;
mod grid_api;
mod grid_cache;
#[cfg(any(target_os = "android", all(test, unix)))]
mod import;
mod model;
mod symbols;
#[cfg(any(test, target_os = "android"))]
mod touch;
mod vault;
mod view;
