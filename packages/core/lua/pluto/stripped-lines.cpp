#include <cstring>

#include "lua.h"
#include "ldebug.h"
#include "lobject.h"
#include "lgc.h"
#include "lstate.h"
#include "lstring.h"

static int StrippedFrame(lua_State *L, int level, char *chunk, size_t capacity, int *line_defined, int *pc)
{
    lua_Debug ar;
    if (!lua_getstack(L, level, &ar) || !lua_getinfo(L, "S", &ar)) return 0;
    CallInfo *ci = ar.i_ci;
    if (!isLua(ci)) return 0;
    Proto *p = ci_func(ci)->p;
    if (p->sizelineinfo > 0) return 0;
    std::strncpy(chunk, ar.short_src, capacity - 1);
    chunk[capacity - 1] = '\0';
    *line_defined = p->linedefined;
    *pc = pcRel(ci->u.l.savedpc, p);
    return 1;
}

extern "C" int astral_lua_stripped_site(lua_State *L, char *chunk, size_t capacity, int *line_defined, int *pc, int *raised)
{
    if (capacity == 0) return 0;
    for (int level = 1; level <= 2; level++) {
        if (StrippedFrame(L, level, chunk, capacity, line_defined, pc)) {
            *raised = level == 2;
            return 1;
        }
        lua_Debug ar;
        if (!lua_getstack(L, level, &ar) || !lua_getinfo(L, "S", &ar) || ar.what[0] != 'C') return 0;
    }
    return 0;
}

static int FunctionLine(const Proto *p, int line_defined, int pc)
{
    if (p->linedefined == line_defined && p->sizelineinfo > 0 && pc >= 0 && pc < p->sizecode) return luaG_getfuncline(p, pc);
    for (int index = 0; index < p->sizep; index++) {
        int line = FunctionLine(p->p[index], line_defined, pc);
        if (line >= 0) return line;
    }
    return -1;
}

extern "C" int astral_lua_function_line(lua_State *L, int line_defined, int pc)
{
    if (lua_type(L, -1) != LUA_TFUNCTION || lua_iscfunction(L, -1)) return -1;
    const LClosure *closure = clLvalue(s2v(L->top.p - 1));
    return FunctionLine(closure->p, line_defined, pc);
}

static void NameProto(lua_State *L, Proto *p, TString *source)
{
    if (p->source == nullptr) {
        p->source = source;
        luaC_objbarrier(L, p, source);
    }
    for (int index = 0; index < p->sizep; index++) NameProto(L, p->p[index], source);
}

extern "C" void astral_lua_name_stripped(lua_State *L, const char *chunk)
{
    if (lua_type(L, -1) != LUA_TFUNCTION || lua_iscfunction(L, -1)) return;
    LClosure *closure = clLvalue(s2v(L->top.p - 1));
    TString *source = luaS_new(L, chunk);
    NameProto(L, closure->p, source);
}
