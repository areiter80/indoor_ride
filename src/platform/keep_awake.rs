//! Keep the computer and its display awake while a ride runs, so the screen stays
//! readable and the Bluetooth link isn't put to sleep.

/// Keeps the computer and display awake until dropped.
pub struct KeepAwake {
    _guard: Option<keepawake::KeepAwake>,
}

impl KeepAwake {
    /// Ask the system to keep the computer and display awake. If it can't, the ride goes
    /// on and the problem is logged.
    pub fn start() -> Self {
        let guard = keepawake::Builder::default()
            .display(true)
            .idle(true)
            .reason("Riding a workout")
            .app_name("Indoor Ride")
            .app_reverse_domain("io.github.areiter80.indoor-ride")
            .create();
        match guard {
            Ok(guard) => {
                tracing::info!("Keeping the computer and display awake during the ride");
                Self {
                    _guard: Some(guard),
                }
            }
            Err(e) => {
                tracing::warn!("Could not keep the computer awake during the ride: {e}");
                Self { _guard: None }
            }
        }
    }

    /// Whether the system agreed.
    pub fn is_active(&self) -> bool {
        self._guard.is_some()
    }
}

impl Drop for KeepAwake {
    fn drop(&mut self) {
        if self._guard.is_some() {
            tracing::info!("The computer and display may sleep again");
        }
    }
}
