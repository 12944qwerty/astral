#include <stdbool.h>
#include <stdint.h>

typedef struct {
    uint32_t platform;
    uint32_t version;
} AstralBuildVersion;

extern bool _availability_version_check(uint32_t count, AstralBuildVersion versions[]);

static uint32_t PackedVersion(uint32_t major, uint32_t minor, uint32_t subminor)
{
    return ((major & 0xffff) << 16) | ((minor & 0xff) << 8) | (subminor & 0xff);
}

int32_t __isPlatformVersionAtLeast(uint32_t platform, uint32_t major, uint32_t minor, uint32_t subminor)
{
    AstralBuildVersion versions[] = {{platform, PackedVersion(major, minor, subminor)}};
    return _availability_version_check(1, versions);
}
