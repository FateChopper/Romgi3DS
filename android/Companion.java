package dev.fatechopper.romgi;

/**
 * Give Android a distinct task identity for the handheld's second display.
 * NativeActivity loads libromgi for both windows in the same process.
 * Rendering, input and window lifetime stay in Rust.
 */
public final class Companion extends android.app.NativeActivity {}
