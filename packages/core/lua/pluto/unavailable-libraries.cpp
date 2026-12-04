#include "lauxlib.h"
#include "lualib.h"

static const luaL_Reg kUnavailable[] = {{nullptr, nullptr}};

static int OpenUnavailable(lua_State *L)
{
    return luaL_error(L, "this Pluto library is not available to astral plugins");
}

#define ASTRAL_UNAVAILABLE(name) const Pluto::PreloadedLibrary Pluto::preloaded_##name{#name, kUnavailable, &OpenUnavailable};

ASTRAL_UNAVAILABLE(json)
ASTRAL_UNAVAILABLE(assert)
ASTRAL_UNAVAILABLE(regex)
ASTRAL_UNAVAILABLE(vector3)
ASTRAL_UNAVAILABLE(star)
ASTRAL_UNAVAILABLE(cat)
ASTRAL_UNAVAILABLE(http)
ASTRAL_UNAVAILABLE(scheduler)
ASTRAL_UNAVAILABLE(ffi)
ASTRAL_UNAVAILABLE(canvas)
ASTRAL_UNAVAILABLE(wasm)
ASTRAL_UNAVAILABLE(socket)

const Pluto::ConstexprLibrary Pluto::constexpr_io{"io", kUnavailable};
