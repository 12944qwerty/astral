#[repr(C)]
struct BuildVersion {
    platform: u32,
    version: u32,
}

unsafe extern "C" {
    #[link_name = "_availability_version_check"]
    fn availability_version_check(count: u32, versions: *const BuildVersion) -> bool;
}

const fn packed_version(major: u32, minor: u32, subminor: u32) -> u32 {
    ((major & 0xffff) << 16) | ((minor & 0xff) << 8) | (subminor & 0xff)
}

#[unsafe(export_name = "__isPlatformVersionAtLeast")]
extern "C" fn is_platform_version_at_least(platform: u32, major: u32, minor: u32, subminor: u32) -> i32 {
    let versions = [BuildVersion {
        platform,
        version: packed_version(major, minor, subminor),
    }];
    i32::from(unsafe { availability_version_check(1, versions.as_ptr()) })
}
