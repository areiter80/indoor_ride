//! Input handling module for keyboard, touch, and gesture support.
//!
//! Provides unified input handling including keyboard shortcuts,
//! touch gestures, and gesture recognition.
pub mod keyboard;

// Re-export types
pub use keyboard::{KeyAction, KeyboardHandler, KeyboardShortcut};
