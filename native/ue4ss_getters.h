/* Game-thread-only UE4SS reflection for the HUD and LevelLoader DLLs.
 * Resolve the public UE4SS exports once per DLL. There are no actor or
 * engine offsets here. Each caller owns its weak references and names
 * the specific parameterless getters it accepts. */
#pragma once
#include <windows.h>
#include <stdint.h>

typedef uint64_t ue_weak; /* FWeakObjectPtr: object index and serial */
typedef void *(*ue_make_weak_fn)(ue_weak *, const void *);
typedef void *(*ue_get_fn)(const ue_weak *);
typedef void *(*ue_find_fn)(void *, const wchar_t *);
typedef const uint16_t *(*ue_u16_fn)(const void *);
typedef const uint8_t *(*ue_u8_fn)(const void *);
typedef void (*ue_call_fn)(void *, void *, void *);

static struct {
    ue_make_weak_fn weak;
    ue_get_fn get;
    ue_find_fn fn;
    ue_u16_fn size, ret;
    ue_u8_fn nargs;
    ue_call_fn call;
} ue_getters;

static __inline int ue_getters_resolve(void) {
    static int resolved;
    if (resolved) return resolved > 0;
    HMODULE m = GetModuleHandleA("UE4SS.dll");
    if (!m) return 0;
    resolved = -1;
#define UE_LINK(type, field, name) if ((ue_getters.field = (type)GetProcAddress(m, name)) == NULL) return 0
    UE_LINK(ue_make_weak_fn, weak, "??0FWeakObjectPtr@Unreal@RC@@QEAA@PEBVUObject@12@@Z");
    UE_LINK(ue_get_fn, get, "?Get@FWeakObjectPtr@Unreal@RC@@QEBAPEAVUObject@23@XZ");
    UE_LINK(ue_find_fn, fn, "?GetFunctionByNameInChain@UObject@Unreal@RC@@QEAAPEAVUFunction@23@PEB_W@Z");
    UE_LINK(ue_u16_fn, size, "?GetParmsSize@UFunction@Unreal@RC@@QEBAAEBGXZ");
    UE_LINK(ue_u16_fn, ret, "?GetReturnValueOffset@UFunction@Unreal@RC@@QEBAAEBGXZ");
    UE_LINK(ue_u8_fn, nargs, "?GetNumParms@UFunction@Unreal@RC@@QEBAAEBEXZ");
    UE_LINK(ue_call_fn, call, "?ProcessEvent@UObject@Unreal@RC@@QEAAXPEAVUFunction@23@PEAX@Z");
#undef UE_LINK
    resolved = 1;
    return 1;
}

/* In particular, no input parameters, padding or hidden output fields. */
static int ue_getter(void *fn, unsigned bytes) {
    return fn && *ue_getters.size(fn) == bytes && *ue_getters.ret(fn) == 0 && *ue_getters.nargs(fn) == 1;
}
