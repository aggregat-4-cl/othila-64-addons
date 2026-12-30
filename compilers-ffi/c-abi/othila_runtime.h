/*
 * othila_runtime.h - C ABI for Othila 64 / Hipatia host runtimes.
 *
 * Copyright (c) 2026 Aggregat 4 - Chile
 * SPDX-License-Identifier: MIT
 *
 * This header defines the stable, little-endian on-disk layout of the
 * Othila image (.himg), the fixed 2 MiB SRAM map, and the C entry points
 * exported by a compatible runtime library.
 *
 * ABI rules:
 *   - All multi-byte integer fields in .himg are little-endian.
 *   - Status codes are 0 (OTHILA_OK) or negative OthilaStatus values.
 *   - The runtime handle is opaque to callers; ownership stays with the
 *     runtime returned by othila_runtime_create().
 *   - OthilaRuntime is not thread-safe. External synchronization is
 *     required when one handle is shared between threads.
 */

#ifndef OTHILA_RUNTIME_H
#define OTHILA_RUNTIME_H

#include <stddef.h>
#include <stdint.h>

#if defined(_WIN32) && defined(OTHILA_RUNTIME_SHARED)
#  if defined(OTHILA_RUNTIME_BUILD)
#    define OTHILA_API __declspec(dllexport)
#  else
#    define OTHILA_API __declspec(dllimport)
#  endif
#elif defined(__GNUC__) && defined(OTHILA_RUNTIME_SHARED)
#  define OTHILA_API __attribute__((visibility("default")))
#else
#  define OTHILA_API
#endif

#ifdef __cplusplus
extern "C" {
#endif

/* ------------------------------------------------------------------------- */
/* Versions, limits and .himg constants                                      */
/* ------------------------------------------------------------------------- */

#define OTHILA_HIMG_MAGIC             "HOLL"
#define OTHILA_HIMG_MAGIC_LEN         4u
#define OTHILA_HIMG_VERSION           1u
#define OTHILA_HIMG_HEADER_SIZE       80u
#define OTHILA_HIMG_PROFILE_MAX       32u
#define OTHILA_HIMG_RO_MAGIC          "RO_WEIGHTS"
#define OTHILA_HIMG_RO_MAGIC_LEN      10u
#define OTHILA_HIMG_RO_SECTION_SIZE   16u
#define OTHILA_HIMG_MAX_CODE_WORDS    4096u
#define OTHILA_HIMG_MAX_WEIGHT_BYTES  65536u

/* flags at header offset 60 */
#define OTHILA_HIMG_FLAG_OPTIMIZED    0x00000001u
#define OTHILA_HIMG_FLAG_SAVED_SHIFT  8u
#define OTHILA_HIMG_FLAG_SAVED_MASK   0xFFFFFF00u

/* ------------------------------------------------------------------------- */
/* Memory geometry                                                           */
/* ------------------------------------------------------------------------- */

#define OTHILA_SRAM_SIZE              (2u * 1024u * 1024u)  /* 2 MiB            */
#define OTHILA_PAGE_SIZE              (64u * 1024u)         /* 64 KiB           */
#define OTHILA_NUM_PAGES              32u
#define OTHILA_CLUSTER_COUNT          4u
#define OTHILA_TENSOR_DIM             64u
#define OTHILA_TENSOR_ELEMENTS        4096u                 /* 64 x 64          */
#define OTHILA_TENSOR_REGISTERS       8u                    /* T0..T7           */
#define OTHILA_ACC_REGISTERS          4u                    /* ACC0..ACC3       */
#define OTHILA_QUBIT_COUNT            8u                    /* Q0..Q7           */

/* Fixed SRAM map shared by the compiler, assembler and golden VM. */
#define OTHILA_SRAM_WEIGHT_ADDR       0x00010000u
#define OTHILA_SRAM_WEIGHT_END        0x00020000u
#define OTHILA_SRAM_WEIGHT_SIZE       0x00010000u           /* 64 KiB           */

#define OTHILA_SRAM_TELEMETRY_ADDR    0x00028000u
#define OTHILA_SRAM_TELEMETRY_END     0x00028800u
#define OTHILA_SRAM_TELEMETRY_SIZE    0x00000800u           /* 2 KiB            */

#define OTHILA_SRAM_NOC_FRAME_ADDR    0x00030000u
#define OTHILA_SRAM_NOC_FRAME_END     0x00030080u
#define OTHILA_SRAM_NOC_FRAME_SIZE    0x00000080u           /* 128 B            */

#define OTHILA_SRAM_NOC_TAG_ADDR      0x00032000u
#define OTHILA_SRAM_NOC_TAG_END       0x00032008u
#define OTHILA_SRAM_NOC_TAG_SIZE      0x00000008u           /* 8 B              */

#define OTHILA_SRAM_TENSOR_COPY_ADDR  0x00038000u
#define OTHILA_SRAM_TENSOR_COPY_END   0x00040000u
#define OTHILA_SRAM_TENSOR_COPY_SIZE  0x00008000u           /* 32 KiB           */

#define OTHILA_SRAM_SCRATCH_ADDR      0x00040000u
#define OTHILA_SRAM_SCRATCH_END       0x00180000u
#define OTHILA_SRAM_SCRATCH_SIZE      0x00140000u           /* 1.25 MiB         */

#define OTHILA_SRAM_CODE_ADDR         0x00180000u
#define OTHILA_SRAM_CODE_END          0x00188000u
#define OTHILA_SRAM_CODE_SIZE         0x00008000u           /* 32 KiB           */

#define OTHILA_SRAM_RESERVED_ADDR     0x00188000u
#define OTHILA_SRAM_RESERVED_END      0x00200000u
#define OTHILA_SRAM_RESERVED_SIZE     0x00078000u           /* 480 KiB          */

#define OTHILA_SRAM_DEFAULT_ENTRY     OTHILA_SRAM_CODE_ADDR
#define OTHILA_SRAM_MAP_END           OTHILA_SRAM_SIZE

/* Register identifiers used by othila_read_tensor(). */
#define OTHILA_TENSOR_T0              0u
#define OTHILA_TENSOR_T7              7u
#define OTHILA_ACC_ACC0               0u
#define OTHILA_ACC_ACC3               3u

/* ------------------------------------------------------------------------- */
/* .himg binary structures                                                   */
/* ------------------------------------------------------------------------- */

#if defined(_MSC_VER)
#pragma pack(push, 1)
#define OTHILA_PACKED
#else
#define OTHILA_PACKED __attribute__((packed))
#endif

/*
 * 80-byte image header at offset 0.
 *
 * Layout:
 *   0   4   magic[4]       "HOLL"
 *   4   2   version        u16 little-endian (currently 1)
 *   6   2   header_size    u16 little-endian (80)
 *   8   32  profile[32]    NUL-padded UTF-8 profile name
 *   40  8   entry_pc       u64 little-endian
 *   48  8   code_base      u64 little-endian
 *   56  4   code_words     u32 little-endian
 *   60  4   flags          u32 little-endian
 *   64  8   weight_addr    u64 little-endian
 *   72  8   weight_len     u64 little-endian (fits in u32)
 *
 * After the header come code_words 64-bit little-endian instructions,
 * followed by an OthilaHimgRoSection and weight_len payload bytes.
 */
typedef struct OTHILA_PACKED OthilaHimgHeader {
    char     magic[OTHILA_HIMG_MAGIC_LEN];
    uint16_t version;
    uint16_t header_size;
    char     profile[OTHILA_HIMG_PROFILE_MAX];
    uint64_t entry_pc;
    uint64_t code_base;
    uint32_t code_words;
    uint32_t flags;
    uint64_t weight_addr;
    uint64_t weight_len;
} OthilaHimgHeader;

/*
 * 16-byte read-only weights section header.
 *
 * Offset 0 is the 10-byte ASCII tag "RO_WEIGHTS", offsets 10..11 are
 * reserved padding, and offset 12 is the u32 little-endian payload length.
 * Payload bytes begin at offset 16.
 */
typedef struct OTHILA_PACKED OthilaHimgRoSection {
    char     magic[OTHILA_HIMG_RO_MAGIC_LEN];
    uint16_t reserved0;
    uint32_t weight_len;
} OthilaHimgRoSection;

#if defined(_MSC_VER)
#pragma pack(pop)
#endif

/*
 * Convenience constants for locating sections from a validated image.
 * The code section starts at OTHILA_HIMG_HEADER_SIZE (80).
 * The RO_WEIGHTS section starts immediately after the code words:
 *     80 + code_words * 8
 * Weight payload bytes start at:
 *     80 + code_words * 8 + 16
 */
#define OTHILA_HIMG_CODE_OFFSET       80u
#define OTHILA_HIMG_RO_OFFSET(words)  (OTHILA_HIMG_HEADER_SIZE + ((size_t)(words) * 8u))
#define OTHILA_HIMG_WEIGHTS_OFFSET(words) \
    (OTHILA_HIMG_HEADER_SIZE + ((size_t)(words) * 8u) + OTHILA_HIMG_RO_SECTION_SIZE)

/* ------------------------------------------------------------------------- */
/* Status codes                                                              */
/* ------------------------------------------------------------------------- */

typedef enum OthilaStatus {
    OTHILA_OK                 =  0,
    OTHILA_EINVAL             = -1,  /* invalid argument or image format        */
    OTHILA_ENOMEM             = -2,  /* host allocation failure                 */
    OTHILA_EIO                = -3,  /* host I/O or process failure             */
    OTHILA_ETRAP              = -4,  /* VM trap while stepping                  */
    OTHILA_EUNSUPPORTED       = -5,  /* unsupported ABI or feature              */
    OTHILA_EBUSY              = -6,  /* runtime already initialized or running  */
    OTHILA_EBUFFER_TOO_SMALL  = -7   /* output buffer cannot hold tensor        */
} OthilaStatus;

/* ------------------------------------------------------------------------- */
/* Opaque runtime handle                                                     */
/* ------------------------------------------------------------------------- */

typedef struct OthilaRuntime OthilaRuntime;

/*
 * Create and destroy a runtime.
 *
 * profile_name is a built-in profile name (for example "silicon_gen9",
 * "rubidium", "photonic" or "cryogenic") or a path to a .qprf/.qdrv file.
 * Passing NULL selects the default silicon_gen9 profile.
 *
 * othila_runtime_create() returns NULL on failure.
 */
OTHILA_API OthilaRuntime *othila_runtime_create(const char *profile_name);
OTHILA_API void othila_runtime_destroy(OthilaRuntime *runtime);

/*
 * Load a validated .himg image into the SRAM of cluster 0..3.
 *
 * The runtime copies code words and, when weight_len > 0, the RO_WEIGHTS
 * payload into the fixed SRAM map. The image buffer must remain readable
 * for the duration of the call only. Returns OTHILA_OK or a negative
 * OthilaStatus. OTHILA_EINVAL indicates malformed header/sections,
 * invalid cluster, or out-of-range addresses.
 */
OTHILA_API int othila_load_img(OthilaRuntime *runtime,
                               const uint8_t *image,
                               size_t image_len,
                               uint8_t cluster);

/*
 * Select which cluster executes on the next othila_step() call (0..3).
 */
OTHILA_API int othila_set_cluster(OthilaRuntime *runtime, uint8_t cluster);

/*
 * Execute one instruction in the currently selected cluster.
 *
 * Returns:
 *   OTHILA_OK        instruction retired, or the core was already halted
 *                    (check othila_halted() after every call)
 *   OTHILA_ETRAP     architectural trap; see othila_last_trap()
 *   other negative   OthilaStatus
 *
 * A compatible implementation leaves a halted core unchanged and exposes
 * othila_halted() for loop termination.
 */
OTHILA_API int othila_step(OthilaRuntime *runtime);

/*
 * Run until halt, trap, or max_steps is reached.
 * Writes the number of retired steps to *steps_out when non-NULL.
 */
OTHILA_API int othila_run(OthilaRuntime *runtime,
                          uint64_t max_steps,
                          uint64_t *steps_out);

/*
 * Read tensor or accumulator state for a cluster.
 *
 * tensor_reg is T0..T7 (0..7) or, when accumulator is non-zero, ACC0..ACC3
 * (0..3). real_out and imag_out each receive up to max_elems float values
 * in row-major 64x64 order. imag_out may be NULL for real-only reads.
 * max_elems must be at least OTHILA_TENSOR_ELEMENTS (4096).
 *
 * Returns OTHILA_OK, OTHILA_EINVAL for bad handles/indices, or
 * OTHILA_EBUFFER_TOO_SMALL when max_elems < OTHILA_TENSOR_ELEMENTS.
 * The function copies through 4096 elements per output buffer; callers may
 * pass smaller arrays only if they accept the documented error.
 */
OTHILA_API int othila_read_tensor(const OthilaRuntime *runtime,
                                  uint8_t cluster,
                                  uint8_t tensor_reg,
                                  int accumulator,
                                  float *real_out,
                                  float *imag_out,
                                  size_t max_elems);

/*
 * State inspection helpers. All are safe on a valid handle and never trap.
 */
OTHILA_API int      othila_halted(const OthilaRuntime *runtime);
OTHILA_API uint64_t othila_cycles(const OthilaRuntime *runtime);
OTHILA_API int      othila_last_trap(const OthilaRuntime *runtime);
OTHILA_API const char *othila_status_name(int status);

/* ------------------------------------------------------------------------- */
/* Compile-time layout checks (C11 and C++)                                  */
/* ------------------------------------------------------------------------- */

#ifdef __cplusplus
static_assert(sizeof(OthilaHimgHeader) == OTHILA_HIMG_HEADER_SIZE,
              "OthilaHimgHeader must be 80 bytes");
static_assert(sizeof(OthilaHimgRoSection) == OTHILA_HIMG_RO_SECTION_SIZE,
              "OthilaHimgRoSection must be 16 bytes");
#elif defined(__STDC_VERSION__) && __STDC_VERSION__ >= 201112L
_Static_assert(sizeof(OthilaHimgHeader) == OTHILA_HIMG_HEADER_SIZE,
               "OthilaHimgHeader must be 80 bytes");
_Static_assert(sizeof(OthilaHimgRoSection) == OTHILA_HIMG_RO_SECTION_SIZE,
               "OthilaHimgRoSection must be 16 bytes");
#endif

#ifdef __cplusplus
} /* extern "C" */
#endif

#endif /* OTHILA_RUNTIME_H */
