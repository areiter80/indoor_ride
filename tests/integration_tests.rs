//! Root test file that includes all test modules.

// Test helpers and mocks are shared across many tests, and not every helper
// is used by every build; tests also build fixtures field by field.
#![allow(
    dead_code,
    clippy::field_reassign_with_default,
    clippy::assertions_on_constants,
    clippy::arc_with_non_send_sync,
    clippy::too_many_arguments,
    clippy::type_complexity,
    clippy::vec_init_then_push
)]

mod integration;
mod unit;
