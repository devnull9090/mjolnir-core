/*
 * C11 ABI Header for `crates/mjolnir-sim-cabi` (`mjolnir_sim_cabi.lib`).
 *
 * Clean-room Rust rescue shims over `blam-sim` for native DLLs if an update
 * strips or alters functions in `HaloSimulation_tag_release.dll`.
 */

#ifndef MJOLNIR_SIM_CABI_H
#define MJOLNIR_SIM_CABI_H

#include <stddef.h>
#include <stdint.h>

#include "blam_cu4_abi.h"

#define MJOLNIR_SIM_CABI_EXPECTED_VERSION 1u

typedef struct MjolnirFilmHeaderSummaryC {
    uint8_t  magic_found;
    uint8_t  film_mode;
    uint16_t tick_rate;
    uint32_t header_bytes;
    uint64_t total_bytes;
} MjolnirFilmHeaderSummaryC;

BLAM_CU4_STATIC_ASSERT(sizeof(MjolnirFilmHeaderSummaryC) == 16,
                       "MjolnirFilmHeaderSummaryC must be 16 bytes");

#ifdef __cplusplus
extern "C" {
#endif

uint32_t mjolnir_sim_cabi_version(void);
int32_t  mjolnir_sim_hs_eval(const uint8_t *expr_utf8, size_t expr_len,
                             uint8_t *out_buf, size_t out_cap, size_t *out_written);
int32_t  mjolnir_sim_forge_validate_properties(const uint8_t *props_28b);
int32_t  mjolnir_sim_forge_snap_basis(float *fwd, float *up);
int32_t  mjolnir_sim_megalo_action101_safe(uint8_t slot);
int32_t  mjolnir_sim_film_inspect_header(const uint8_t *data, size_t len,
                                         MjolnirFilmHeaderSummaryC *out_summary);

#ifdef __cplusplus
}
#endif

#endif /* MJOLNIR_SIM_CABI_H */
