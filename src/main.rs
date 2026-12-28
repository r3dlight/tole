use nih_plug::prelude::*;
use std::sync::atomic::Ordering;

fn main() {
    // `TOLE_DEMO=1` plays a drum and a plucked note into the plate, to work on the interface
    // without a host.
    if std::env::var("TOLE_DEMO").is_ok_and(|value| !value.is_empty()) {
        tole::DEMO.store(true, Ordering::Relaxed);
    }
    nih_export_standalone::<tole::Tole>();
}
