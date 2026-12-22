# Why CU5 rebuilds its shaders at every start

**Status:** cause proven and fix tested on PC 1 (RTX 5090, driver 32.0.16.2147), 2026-12-21.
**Builds:** CU4 `2026.08.11.1121610.2`, CU5 `2026.12.15.1174353.4` (Steam `27436018`).

## Cause

Windows keeps a Direct3D shader cache for each game under
`%LOCALAPPDATA%\D3DSCache`. Each cache stores the application version it was
filled with. In our traces, setting a version on a cache stored as version 0
kept its contents. Creating a device with version 0 on a cache that had a
version emptied it.

The game creates Direct3D 12 devices in this order, in both builds:

1. NVIDIA's DLSS plugin starts (`NGXVulkanRHIPreInit`). It asks Unreal which
   graphics API is selected, to find out whether that is Vulkan. Answering
   creates three short-lived Direct3D 12 test devices. The game has not
   identified itself yet, so they have version 0.
2. The game's `HaloAdvancedShaderDelivery` plugin sets the application
   identity: name `Meteorite`, version `1.0.<changelist>`.
3. The real rendering device is created.

The code and settings of both plugins are the same in CU4 and CU5. The
Direct3D runtime shipped beside the game is not. CU4 has `D3D12Core.dll`
1.619.1, which kept version 0 for step 3. CU5 has 1.619.5, which uses the
identity from step 2. The stored version therefore goes from the build's
version to 0 and back at every start, and the change to 0 empties the cache.

Swapping only the runtime between the two builds moves the fault with it. None
of these runs had mods:

| Game | Direct3D runtime | Stored version | Cache at the next start |
|---|---|---|---|
| CU4 | 1.619.1 (its own) | stays 0 | kept, 14,956 entries |
| CU4 | 1.619.5 (from CU5) | changes | emptied, 23,861 to 2 |
| CU5 | 1.619.1 (from CU4) | stays 0 | kept, 8,962 entries |
| CU5 | 1.619.5 (its own) | changes | emptied, 10,737 to 0 |

## Fix

The second plugin sets an identity only if `ApplicationGuid` in
`[AdvancedShaderDelivery]` is a valid GUID. This override in
`%LOCALAPPDATA%\Unreal Engine\Engine\Config\UserEngine.ini` stops it, on the
Steam and the Xbox app's build alike:

```ini
[AdvancedShaderDelivery]
ApplicationGuid=Disabled
```

The version then stays 0, as on CU4 (1 on the Xbox app's build). The first start after the change empties
the cache once more. Later starts keep it. The launcher writes this file
(**Settings > Keep shaders between launches**, on by default) and removes it
when the option is turned off or the mods are uninstalled. It writes it again
when it is next opened, or starts the game, with the option on. It changes no game
files.

## Measurements

Steam CU5 install with mods, from process start until the shader counter
reached 0:

| Start | Time |
|---|---|
| With the fix, filling the empty cache | 303 s |
| With the fix, next two starts | 25 s, 24 s |
| Without the fix | 354 s, 320 s |

The Xbox app's build has the same fault when started inside its package with
`-noeac`: 4,689 entries fell to 9. With the fix the second and third
starts kept it, and it grew to 2,962 and then 4,044.

Test this from an ordinary terminal. A tool that runs inside a packaged app
can write `%LOCALAPPDATA%\Unreal Engine` to a private copy that the game does
not see.

Not tested: starts through Easy Anti-Cheat, the Xbox app's own start (it has a
separate cache and may not have the fault), and AMD, Intel or older NVIDIA
graphics cards.

## Limits

The same lines in the game's own `Saved\Config\Windows\Engine.ini` work for
one start only, because the game deletes them.

The identity exists for precompiled shaders delivered by a store. Without it,
the game cannot use any that are delivered that way.
