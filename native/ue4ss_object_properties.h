/* Game-thread comparisons of reflected UObject identities. Shared by
 * HUD camera bindings and fireteam rows. No engine layout offsets. */
#pragma once
#include "ue4ss_getters.h"

typedef const int *(*hud_width_fn)(const void *);
typedef void *const *(*hud_object_fn)(void *, const void *, int);
static struct {
    ue_find_fn prop;
    hud_width_fn width;
    hud_object_fn object;
} hud_properties;

static __inline int hud_properties_resolve(void) {
    static int resolved;
    if (resolved) return resolved > 0;
    HMODULE m = GetModuleHandleA("UE4SS.dll");
    if (!m) return 0;
    hud_properties.prop = (ue_find_fn)GetProcAddress(m, "?GetPropertyByNameInChain@UObject@Unreal@RC@@QEAAPEAVFProperty@23@PEB_W@Z");
    hud_properties.width = (hud_width_fn)GetProcAddress(m, "?GetElementSize@FProperty@Unreal@RC@@QEBAAEBHXZ");
    hud_properties.object = (hud_object_fn)GetProcAddress(m,
        "?GetPropertyValueInContainer@?$TProperty@PEAVUObject@Unreal@RC@@VFObjectPropertyBase@23@@Unreal@RC@@QEAAAEBQEAVUObject@23@PEBXH@Z");
    resolved = hud_properties.prop && hud_properties.width && hud_properties.object ? 1 : -1;
    return resolved > 0;
}
