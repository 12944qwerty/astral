use workspace_hack as _;

#[cfg(all(target_os = "ios", linux_host))]
mod availability;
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
