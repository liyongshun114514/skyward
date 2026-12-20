//! PLK110: wait for the real KGSL character device, not a jail placeholder.
use anyhow::{Context, Result, bail};
use std::time::Duration;

pub const NODE: &str = "/dev/kgsl-3d0";

pub fn ensure_ready(
    mut ready: impl FnMut() -> Result<bool>,
    load: impl FnOnce() -> Result<()>,
    stopped: impl Fn() -> bool,
    mut wait: impl FnMut(Duration),
) -> Result<()> {
    if stopped() { bail!("cancelled"); }
    if ready()? { return Ok(()); }
    let result = load();
    if let Err(e) = result {
        if ready()? { return Ok(()); }
        return Err(e).context("GPU: msm_kgsl failed to load");
    }
    for attempt in 0..=100 {
        if stopped() { bail!("cancelled"); }
        if ready()? { return Ok(()); }
        if attempt < 100 { wait(Duration::from_millis(50)); }
    }
    bail!("GPU: msm_kgsl loaded but {NODE} is missing after 5 s")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn existing_device_needs_no_driver_or_delay() {
        ensure_ready(|| Ok(true), || panic!(), || false, |_| panic!()).unwrap();
    }

    #[test]
    fn delayed_device_is_accepted() {
        let ticks = Cell::new(0);
        ensure_ready(|| Ok(ticks.get() == 6), || Ok(()), || false, |_| ticks.set(ticks.get() + 1)).unwrap();
        assert_eq!(ticks.get(), 6);
    }

    #[test]
    fn missing_node_times_out() {
        let mut elapsed = Duration::ZERO;
        let err = ensure_ready(|| Ok(false), || Ok(()), || false, |dt| elapsed += dt).unwrap_err();
        assert_eq!(elapsed, Duration::from_secs(5));
        assert!(err.to_string().contains(NODE));
    }

    #[test]
    fn driver_errors_and_cancellation_stop_startup() {
        let err = ensure_ready(|| Ok(false), || bail!("no module"), || false, |_| panic!()).unwrap_err();
        assert!(format!("{err:#}").contains("no module"));
        assert!(ensure_ready(|| panic!(), || panic!(), || true, |_| panic!()).is_err());
    }
}
