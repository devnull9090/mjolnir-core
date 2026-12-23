/* The host's PlayFab endpoint on a joined client: keeps the game from taking
   another client's departure for the host's (host_endpoint_core.h says why).

   The socket layer's EndpointDestroyed handler (exe 0x7185e00 on Steam CU5,
   0x6cd7030 on the Game Pass CU5) is hooked. Before it runs, a wrong
   remembered id (+0x180) becomes the one the lobby publishes; the handler
   then does what it was written to do, for the host's own endpoint too.
   Only on a client: a host's lobby names the host's own endpoint. */
#include "host_endpoint_core.h"

/* The handler from its first byte: (sockets, change). It starts with a test
   and a jump that cannot be moved, so the hook goes in after them, where the
   registers and the stack are still as the caller left them. */
static const unsigned char HE_DESTROYED[] = {
    0x48, 0x85, 0xD2, 0x0F, 0x84, 0,    0,    0,    0,                   /* test rdx, rdx; je out */
    0x55, 0x57, 0x48, 0x8B, 0xEC, 0x48, 0x83, 0xEC, 0x78,                /* push rbp; push rdi; mov rbp, rsp; sub rsp, 78h */
    0x48, 0x89, 0x9C, 0x24, 0x90, 0x00, 0x00, 0x00,                      /* mov [rsp+90h], rbx */
    0x48, 0x8B, 0xF9, 0x48, 0x8B, 0x5A, 0x10,                            /* mov rdi, rcx; mov rbx, [rdx+10h] */
    0x48, 0x85, 0xDB, 0x0F, 0x84, 0,    0,    0,    0,                   /* test rbx, rbx; je */
    0x4C, 0x89, 0x7C, 0x24, 0x50, 0x48, 0x8D, 0x55, 0x30, 0x45, 0x33, 0xFF,
    0x48, 0x8B, 0xCB, 0x4C, 0x89, 0x7D, 0x30, 0xFF, 0x15, 0,    0,    0,    0, /* call PartyEndpointGetNetwork */
    0x85, 0xC0, 0x0F, 0x85, 0,    0,    0,    0,
    0x48, 0x8B, 0x87, 0x20, 0x01, 0x00, 0x00, 0x48, 0x39, 0x45, 0x30};   /* its network against ours (+120h) */
static const unsigned char HE_DESTROYED_MASK[] = {
    1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1,
    1, 1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0,
    1, 1, 1, 1, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1};
typedef char he_mask_fits[sizeof HE_DESTROYED == sizeof HE_DESTROYED_MASK ? 1 : -1];
#define HE_HOOK_AT 9
#define HE_STOLEN 17
/* The remembered id: read here, compared and cleared a few bytes on. */
#define HE_REMEMBERED 0x180
#define HE_READ_AT 0x17e
static const unsigned char HE_READ[] = {0x0F, 0xB7, 0x87, 0x80, 0x01, 0x00, 0x00}; /* movzx eax, word [rdi+180h] */

typedef void(__fastcall *he_destroyed_t)(unsigned char *sockets, const unsigned char *change);
typedef unsigned(__stdcall *he_get_id_t)(void *, unsigned short *);
typedef unsigned(__stdcall *he_is_local_t)(void *, unsigned char *);
typedef long(__stdcall *he_get_property_t)(void *, const char *, const char **);

static he_destroyed_t he_destroyed_tramp;
static he_get_id_t he_get_id;
static he_is_local_t he_is_local;

/* The host's endpoint id as this client's lobby has it, or 0. */
static unsigned he_lobby_host(void) {
    void *lobby = current_lobby;
    if (!lobby || lobby_owned) return 0;
    he_get_property_t get = (he_get_property_t)playfab("PFLobbyGetLobbyProperty");
    const char *value = NULL;
    if (!get || get(lobby, "HOSTCONNECTINFO", &value) < 0) return 0;
    return he_parse(value);
}

static void __fastcall he_hook_destroyed(unsigned char *sockets, const unsigned char *change) {
    __try {
        void *endpoint = *(void *const *)(change + 16);
        unsigned short *remembered = (unsigned short *)(sockets + HE_REMEMBERED);
        unsigned short gone = 0;
        unsigned char local = 1;
        if (endpoint && *remembered != HE_NONE && he_is_local(endpoint, &local) == 0 && !local &&
            he_get_id(endpoint, &gone) == 0) {
            unsigned was = *remembered, now = he_corrected(was, he_lobby_host());
            if (now != was) {
                *remembered = (unsigned short)now;
                fireteam_log("host endpoint: the game had %u, the lobby says %u: corrected as endpoint %u went%s", was,
                             now, gone, gone == was ? " (this would have ended the match here)" : "");
            }
        }
    } __except (EXCEPTION_EXECUTE_HANDLER) {
        fireteam_log("host endpoint: unreadable, left alone");
    }
    he_destroyed_tramp(sockets, change);
}

static const char *hook_host_endpoint(void) {
    static char why[96];
    if (he_destroyed_tramp) return "already hooked";
    int hits;
    unsigned char *fn = scan_get(SCAN_ENDPOINT_DESTROYED, &hits);
    if (!fn) {
        snprintf(why, sizeof why, "handler matched %d times, left alone", hits);
        return why;
    }
    if (memcmp(fn + HE_READ_AT, HE_READ, sizeof HE_READ) != 0) return "the remembered id is not where expected, left alone";
    HMODULE party = GetModuleHandleA(store_dll("PartyWin.dll"));
    if (party) {
        he_get_id = (he_get_id_t)GetProcAddress(party, "PartyEndpointGetUniqueIdentifier");
        he_is_local = (he_is_local_t)GetProcAddress(party, "PartyEndpointIsLocal");
    }
    if (!he_get_id || !he_is_local) return "Party's endpoint functions not found, left alone";
    he_destroyed_tramp = (he_destroyed_t)inline_hook(fn + HE_HOOK_AT, HE_STOLEN, (void *)he_hook_destroyed);
    return he_destroyed_tramp ? "hooked" : "could not hook";
}
