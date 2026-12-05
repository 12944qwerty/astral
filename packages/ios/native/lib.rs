use workspace_hack as _;

#[cfg(target_os = "ios")]
mod access_gate;
#[cfg(target_os = "ios")]
mod facts;
#[cfg(target_os = "ios")]
mod objc;
