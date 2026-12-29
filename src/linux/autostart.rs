//! Scaffold: start at login is not implemented yet.
pub fn is_enabled() -> bool {
    false
}

pub fn set(_enabled: bool) -> anyhow::Result<()> {
    anyhow::bail!("start at login is not implemented on Linux yet")
}
