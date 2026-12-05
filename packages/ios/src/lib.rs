use workspace_hack as _;

#[cfg(target_os = "ios")]
mod assets;
#[cfg(target_os = "ios")]
mod host;
#[cfg(target_os = "ios")]
mod interface;
#[cfg(target_os = "ios")]
mod launch;
#[cfg(target_os = "ios")]
mod phoenix;
#[cfg(target_os = "ios")]
mod runtime;
