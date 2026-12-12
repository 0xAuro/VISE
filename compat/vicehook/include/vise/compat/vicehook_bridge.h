#ifndef VISE_COMPAT_VICEHOOK_BRIDGE_H
#define VISE_COMPAT_VICEHOOK_BRIDGE_H

/*
 * VISE host-side C ABI for binding ViceHook.dll to an active VISE Core session.
 */

#include <stddef.h>
#include <stdint.h>
#include <vise.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef int (VISE_CALL *vise_compat_native_exists_fn)(void* ctx, uint64_t hash);

typedef struct vise_vh_compat_stats_v1 {
    uint32_t size;
    uint32_t host_attached;
    uint32_t active_scripts;
    uint32_t pending_scripts;
    uint32_t keyboard_handlers;
    uint32_t input_block_flags;
    uint32_t overlay_commands;
    uint32_t active_notifications;
    uint32_t loaded_textures;
} vise_vh_compat_stats_v1;

typedef vise_status_t (VISE_CALL *vise_compat_vicehook_init_fn)(
    const vise_host_api_v1* host,
    vise_plugin_info_v1* info);

typedef void (VISE_CALL *vise_compat_vicehook_shutdown_fn)(
    const vise_host_api_v1* host);

typedef void (VISE_CALL *vise_compat_vicehook_set_native_exists_fn)(
    vise_compat_native_exists_fn fn,
    void* ctx);

typedef int (VISE_CALL *vise_compat_vicehook_get_stats_fn)(
    vise_vh_compat_stats_v1* out_stats);

#ifdef __cplusplus
}
#endif

#endif /* VISE_COMPAT_VICEHOOK_BRIDGE_H */
