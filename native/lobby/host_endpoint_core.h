/* The host's PlayFab endpoint on a joined client, the portable part
   (host_endpoint.h hooks the game and writes to fireteam.log).

   The game's PlayFab socket layer keeps one endpoint id as "the host's" for
   as long as Unreal has no connection of its own to compare with. On a client
   it takes the first endpoint of another device that Party reports, whoever
   that is. Joining a lobby with two or more players in it, that can be
   another client. When that player leaves, their endpoint is not Unreal's
   connection but is the remembered id, so the game reports "Host PlayFab
   endpoint destroyed", and goes back to the main menu with the host still
   there (playtest 2026-12-22: one player left, and another was dropped the
   same second).

   The lobby itself says which endpoint is the host's: its HOSTCONNECTINFO
   property, "PlayFab.<endpoint id>". */
#ifndef MJOLNIR_HOST_ENDPOINT_CORE_H
#define MJOLNIR_HOST_ENDPOINT_CORE_H

#include <string.h>

#define HE_NONE 0xffffu /* the game's "no endpoint remembered" */

/* The endpoint id in "PlayFab.<id>", or 0 for anything else. */
static unsigned he_parse(const char *info) {
    static const char prefix[] = "PlayFab.";
    if (!info || strncmp(info, prefix, sizeof prefix - 1) != 0) return 0;
    const char *p = info + sizeof prefix - 1;
    unsigned id = 0;
    if (!*p) return 0;
    for (; *p; p++) {
        if (*p < '0' || *p > '9') return 0;
        id = id * 10 + (unsigned)(*p - '0');
        if (id >= HE_NONE) return 0;
    }
    return id;
}

/* What the game should remember as the host's endpoint: the lobby's id in
   place of a wrong guess. Nothing remembered stays nothing (the next endpoint
   made would fill it), and without the lobby's id the guess stands. */
static unsigned he_corrected(unsigned remembered, unsigned lobby_host) {
    if (remembered == HE_NONE || !lobby_host || lobby_host >= HE_NONE) return remembered;
    return lobby_host;
}

#endif
