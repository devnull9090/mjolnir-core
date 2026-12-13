/*
 * Minimal, pure-C11 RFC 1952 gzip compressor (IEEE 802.3 CRC-32 + RFC 1951
 * Fixed Huffman LZ77 deflate with stored-block fallback for incompressible inputs).
 *
 * Zero external dependencies, MSVC /W4 /WX clean.
 */

#ifndef MJOLNIR_THEATER_GZIP_H
#define MJOLNIR_THEATER_GZIP_H

#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

static inline uint32_t mjolnir_crc32(const uint8_t *data, size_t len) {
    uint32_t crc = 0xffffffffu;
    for (size_t i = 0; i < len; i++) {
        crc ^= (uint32_t)data[i];
        for (int b = 0; b < 8; b++) {
            uint32_t mask = (uint32_t)(-(int32_t)(crc & 1u));
            crc = (crc >> 1) ^ (0xedb88320u & mask);
        }
    }
    return ~crc;
}

typedef struct MjolnirBitWriter {
    uint8_t *data;
    size_t   size;
    size_t   cap;
    uint32_t bitbuf;
    int      bitcnt;
    int      oom;
} MjolnirBitWriter;

static inline int mjolnir_bw_ensure(MjolnirBitWriter *bw, size_t need_more) {
    if (bw->oom) return 0;
    size_t want = bw->size + need_more + 16u;
    if (want <= bw->cap) return 1;
    size_t next = bw->cap ? bw->cap : 4096u;
    while (next < want) {
        if (next > (SIZE_MAX / 2u)) {
            bw->oom = 1;
            return 0;
        }
        next *= 2u;
    }
    uint8_t *p = (uint8_t *)realloc(bw->data, next);
    if (!p) {
        bw->oom = 1;
        return 0;
    }
    bw->data = p;
    bw->cap = next;
    return 1;
}

static inline void mjolnir_bw_put_bits(MjolnirBitWriter *bw, uint32_t val, int nbits) {
    if (bw->oom || nbits <= 0) return;
    bw->bitbuf |= (val & ((1u << nbits) - 1u)) << bw->bitcnt;
    bw->bitcnt += nbits;
    while (bw->bitcnt >= 8) {
        if (!mjolnir_bw_ensure(bw, 1u)) return;
        bw->data[bw->size++] = (uint8_t)(bw->bitbuf & 0xffu);
        bw->bitbuf >>= 8;
        bw->bitcnt -= 8;
    }
}

static inline void mjolnir_bw_put_huff(MjolnirBitWriter *bw, uint32_t code_msb, int nbits) {
    uint32_t rev = 0u;
    for (int i = 0; i < nbits; i++) {
        rev = (rev << 1) | ((code_msb >> i) & 1u);
    }
    mjolnir_bw_put_bits(bw, rev, nbits);
}

static inline void mjolnir_bw_align_byte(MjolnirBitWriter *bw) {
    if (bw->oom || bw->bitcnt == 0) return;
    if (!mjolnir_bw_ensure(bw, 1u)) return;
    bw->data[bw->size++] = (uint8_t)(bw->bitbuf & 0xffu);
    bw->bitbuf = 0u;
    bw->bitcnt = 0;
}

static inline void mjolnir_bw_put_fixed_lit(MjolnirBitWriter *bw, uint32_t sym) {
    if (sym <= 143u) {
        mjolnir_bw_put_huff(bw, 0x30u + sym, 8);
    } else if (sym <= 255u) {
        mjolnir_bw_put_huff(bw, 0x190u + (sym - 144u), 9);
    } else if (sym <= 279u) {
        mjolnir_bw_put_huff(bw, sym - 256u, 7);
    } else {
        mjolnir_bw_put_huff(bw, 0xc0u + (sym - 280u), 8);
    }
}

static inline void mjolnir_bw_emit_match(MjolnirBitWriter *bw, uint32_t len, uint32_t dist) {
    static const uint16_t kLenBase[29] = {
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31,
        35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258
    };
    static const uint8_t kLenExtra[29] = {
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2,
        3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0
    };
    static const uint16_t kDistBase[30] = {
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193,
        257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
        8193, 12289, 16385, 24577
    };
    static const uint8_t kDistExtra[30] = {
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6,
        7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13
    };

    uint32_t lc = 28u;
    for (uint32_t i = 0; i < 29u; i++) {
        if (i == 28u || len < kLenBase[i + 1u]) {
            lc = i;
            break;
        }
    }
    mjolnir_bw_put_fixed_lit(bw, 257u + lc);
    if (kLenExtra[lc]) {
        mjolnir_bw_put_bits(bw, len - kLenBase[lc], kLenExtra[lc]);
    }

    uint32_t dc = 29u;
    for (uint32_t i = 0; i < 30u; i++) {
        if (i == 29u || dist < kDistBase[i + 1u]) {
            dc = i;
            break;
        }
    }
    mjolnir_bw_put_huff(bw, dc, 5);
    if (kDistExtra[dc]) {
        mjolnir_bw_put_bits(bw, dist - kDistBase[dc], kDistExtra[dc]);
    }
}

static inline void mjolnir_bw_put_stored_block(
    MjolnirBitWriter *bw,
    const uint8_t *blk,
    size_t len,
    int is_final
) {
    mjolnir_bw_put_bits(bw, is_final ? 1u : 0u, 1);
    mjolnir_bw_put_bits(bw, 0u, 2); /* BTYPE = 00 stored */
    mjolnir_bw_align_byte(bw);
    if (!mjolnir_bw_ensure(bw, 4u + len)) return;
    uint16_t l16 = (uint16_t)len;
    uint16_t nl16 = (uint16_t)(~l16);
    bw->data[bw->size++] = (uint8_t)(l16 & 0xffu);
    bw->data[bw->size++] = (uint8_t)((l16 >> 8) & 0xffu);
    bw->data[bw->size++] = (uint8_t)(nl16 & 0xffu);
    bw->data[bw->size++] = (uint8_t)((nl16 >> 8) & 0xffu);
    if (len > 0u) {
        memcpy(bw->data + bw->size, blk, len);
        bw->size += len;
    }
}

/**
 * Compresses `in[0..in_len]` into a newly `malloc`-allocated RFC 1952 `.gz` buffer.
 * Caller owns `*out_buf` (`free(*out_buf)`). Returns 1 on success, 0 on OOM/error.
 */
static inline int mjolnir_gzip_compress(
    const uint8_t *in,
    size_t in_len,
    uint8_t **out_buf,
    size_t *out_len
) {
    if (!out_buf || !out_len || (in_len > 0u && !in) || in_len > 0x7ffffff0u) return 0;
    *out_buf = NULL;
    *out_len = 0u;

    enum { HASH_BITS = 14, HASH_SIZE = (1 << HASH_BITS), WIN_SIZE = 32768u, BLK_SIZE = 32768u };
    int32_t *head = (int32_t *)malloc((size_t)HASH_SIZE * sizeof(int32_t));
    int32_t *prev = (int32_t *)malloc((size_t)WIN_SIZE * sizeof(int32_t));
    if (!head || !prev) {
        free(head);
        free(prev);
        return 0;
    }
    for (int i = 0; i < HASH_SIZE; i++) head[i] = -1;
    for (uint32_t i = 0; i < WIN_SIZE; i++) prev[i] = -1;

    MjolnirBitWriter bw;
    memset(&bw, 0, sizeof(bw));
    if (!mjolnir_bw_ensure(&bw, 64u)) {
        free(head);
        free(prev);
        free(bw.data);
        return 0;
    }

    /* RFC 1952 header: ID1, ID2, CM=8 (deflate), FLG=0, MTIME=0, XFL=2, OS=255 */
    static const uint8_t kGzHdr[10] = { 0x1fu, 0x8bu, 0x08u, 0x00u, 0, 0, 0, 0, 0x02u, 0xffu };
    memcpy(bw.data, kGzHdr, sizeof(kGzHdr));
    bw.size = sizeof(kGzHdr);

    if (in_len == 0u) {
        mjolnir_bw_put_stored_block(&bw, NULL, 0u, 1);
    } else {
        size_t pos = 0u;
        while (pos < in_len && !bw.oom) {
            size_t blk_end = pos + (size_t)BLK_SIZE;
            if (blk_end > in_len) blk_end = in_len;
            size_t blk_len = blk_end - pos;
            int is_final = (blk_end == in_len);

            /* Checkpoint bit writer so we can fall back to BTYPE=00 if Fixed Huffman expands. */
            size_t saved_size = bw.size;
            uint32_t saved_bitbuf = bw.bitbuf;
            int saved_bitcnt = bw.bitcnt;

            mjolnir_bw_put_bits(&bw, is_final ? 1u : 0u, 1);
            mjolnir_bw_put_bits(&bw, 1u, 2); /* BTYPE = 01 fixed Huffman */

            size_t cur = pos;
            while (cur < blk_end && !bw.oom) {
                uint32_t best_len = 0u;
                uint32_t best_dist = 0u;
                if (cur + 3u <= blk_end) {
                    uint32_t h = (((uint32_t)in[cur] << 10) ^ ((uint32_t)in[cur + 1u] << 5) ^ (uint32_t)in[cur + 2u])
                                 & (uint32_t)(HASH_SIZE - 1);
                    int32_t cand = head[h];
                    int steps = 0;
                    while (cand >= 0 && steps < 24) {
                        size_t cpos = (size_t)cand;
                        if (cur - cpos > (size_t)WIN_SIZE) break;
                        if (in[cpos] == in[cur] && in[cpos + 1u] == in[cur + 1u] && in[cpos + 2u] == in[cur + 2u]) {
                            size_t max_l = blk_end - cur;
                            if (max_l > 258u) max_l = 258u;
                            uint32_t l = 3u;
                            while ((size_t)l < max_l && in[cpos + l] == in[cur + l]) {
                                l++;
                            }
                            if (l > best_len) {
                                best_len = l;
                                best_dist = (uint32_t)(cur - cpos);
                                if (l >= 258u) break;
                            }
                        }
                        cand = prev[cpos & ((size_t)WIN_SIZE - 1u)];
                        steps++;
                    }
                    prev[cur & ((size_t)WIN_SIZE - 1u)] = head[h];
                    head[h] = (int32_t)cur;
                }

                if (best_len >= 3u) {
                    mjolnir_bw_emit_match(&bw, best_len, best_dist);
                    for (uint32_t k = 1u; k < best_len; k++) {
                        size_t p2 = cur + (size_t)k;
                        if (p2 + 3u <= blk_end) {
                            uint32_t h2 = (((uint32_t)in[p2] << 10) ^ ((uint32_t)in[p2 + 1u] << 5) ^ (uint32_t)in[p2 + 2u])
                                          & (uint32_t)(HASH_SIZE - 1);
                            prev[p2 & ((size_t)WIN_SIZE - 1u)] = head[h2];
                            head[h2] = (int32_t)p2;
                        }
                    }
                    cur += (size_t)best_len;
                } else {
                    mjolnir_bw_put_fixed_lit(&bw, (uint32_t)in[cur]);
                    cur += 1u;
                }
            }
            mjolnir_bw_put_fixed_lit(&bw, 256u); /* EOB */

            /* Compare compressed byte length (+ partial byte) vs raw stored block. */
            size_t fixed_bytes = (bw.size - saved_size) + (bw.bitcnt ? 1u : 0u);
            if (!bw.oom && fixed_bytes >= blk_len + 5u) {
                bw.size = saved_size;
                bw.bitbuf = saved_bitbuf;
                bw.bitcnt = saved_bitcnt;
                mjolnir_bw_put_stored_block(&bw, in + pos, blk_len, is_final);
            }
            pos = blk_end;
        }
    }

    free(head);
    free(prev);

    mjolnir_bw_align_byte(&bw);
    if (!mjolnir_bw_ensure(&bw, 8u)) {
        free(bw.data);
        return 0;
    }

    uint32_t crc = mjolnir_crc32(in, in_len);
    uint32_t isize = (uint32_t)(in_len & 0xffffffffu);
    for (int i = 0; i < 4; i++) bw.data[bw.size++] = (uint8_t)((crc >> (i * 8)) & 0xffu);
    for (int i = 0; i < 4; i++) bw.data[bw.size++] = (uint8_t)((isize >> (i * 8)) & 0xffu);

    if (bw.oom) {
        free(bw.data);
        return 0;
    }
    *out_buf = bw.data;
    *out_len = bw.size;
    return 1;
}

#endif /* MJOLNIR_THEATER_GZIP_H */
