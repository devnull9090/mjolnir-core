/* host_endpoint_core.h: the lobby's host endpoint read, and a wrong guess
 * replaced with it. */
#include <stdio.h>
#include "host_endpoint_core.h"

static int failures, checks;
#define CHECK(cond)                                                                                                    \
    do {                                                                                                               \
        checks++;                                                                                                      \
        if (!(cond)) {                                                                                                 \
            fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);                                            \
            failures++;                                                                                                \
        }                                                                                                              \
    } while (0)

int main(void) {
    CHECK(he_parse("PlayFab.48") == 48);
    CHECK(he_parse("PlayFab.65534") == 65534);
    CHECK(he_parse("PlayFab.65535") == 0); /* the game's "none" */
    CHECK(he_parse("PlayFab.4294967344") == 0);
    CHECK(he_parse("PlayFab.0") == 0);
    CHECK(he_parse("PlayFab.") == 0);
    CHECK(he_parse("PlayFab.48:5000") == 0);
    CHECK(he_parse("PlayFab.-1") == 0);
    CHECK(he_parse("127.0.0.1:7777") == 0);
    CHECK(he_parse("") == 0);
    CHECK(he_parse(NULL) == 0);

    /* 2026-12-22: the leaver's endpoint 3 was remembered, the host's was 48. */
    CHECK(he_corrected(3, he_parse("PlayFab.48")) == 48);
    CHECK(he_corrected(48, 48) == 48);
    /* The lobby not read: the game's guess stands. */
    CHECK(he_corrected(3, 0) == 3);
    /* Nothing remembered: not filled in. */
    CHECK(he_corrected(HE_NONE, 48) == HE_NONE);
    CHECK(he_corrected(3, HE_NONE) == 3);

    printf("host endpoint: %d checks, %d failures\n", checks, failures);
    return failures != 0;
}
