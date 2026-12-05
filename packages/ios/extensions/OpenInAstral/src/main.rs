#![cfg_attr(target_os = "ios", no_main)]

use workspace_hack as _;

#[cfg(target_os = "ios")]
mod handler;

#[cfg(not(target_os = "ios"))]
fn main() {}
