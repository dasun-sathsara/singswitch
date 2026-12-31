/* C ABI between `singswitch.mac` (Blood) and its AppKit shim.
 *
 * Every entry point is main-thread only: off the main thread it returns SSW_ERR_NOT_MAIN (or 0
 * for the boolean and length queries) without touching AppKit. The shim shares the process with
 * pkg/ui's macOS shell, which owns NSApplication and pumps events with nextEventMatchingMask:, so
 * the shim never runs the app, never replaces NSApp's delegate, and only calls
 * +[NSApplication sharedApplication] to make sure NSApp exists.
 */
#ifndef SSW_MAC_H
#define SSW_MAC_H

#include <stddef.h>
#include <stdint.h>

#define SSW_OK 0
#define SSW_ERR_UNSUPPORTED (-1)
#define SSW_ERR_NOT_MAIN (-2)
#define SSW_ERR_INVALID (-3)
#define SSW_ERR_FAILED (-4)
#define SSW_ERR_NOT_OPEN (-5)
#define SSW_ERR_UNBUNDLED (-6)

#define SSW_VISUAL_DISCONNECTED 0u
#define SSW_VISUAL_CONNECTED 1u
#define SSW_VISUAL_TRANSITIONING 2u
#define SSW_VISUAL_BROKEN 3u

#define SSW_EVENT_CLICKED 1u
#define SSW_EVENT_MENU_OPENED 2u
#define SSW_EVENT_MENU_CLOSED 3u
#define SSW_EVENT_APPEARANCE 4u
#define SSW_EVENT_REDUCE_MOTION 5u
#define SSW_EVENT_APP_MENU 6u
#define SSW_EVENT_FS 7u
#define SSW_FS_CONFIG 1u
#define SSW_FS_LOGS 2u

#define SSW_MENU_FLAG_DISABLED 1u
#define SSW_MENU_FLAG_CHECKED 2u

/* Largest accepted menu model, tooltip, and menu nesting. */
#define SSW_MAX_MODEL_BYTES (1u << 20)
#define SSW_MAX_TOOLTIP_BYTES 4096u
#define SSW_MAX_MENU_DEPTH 16u
#define SSW_MAX_MENU_ITEMS 4096u
/* Bounded event FIFO: when full, the oldest event is dropped and counted. */
#define SSW_EVENT_QUEUE_CAP 256u

/* Tray (NSStatusItem). */
int32_t ssw_tray_open(void);
void ssw_tray_close(void);
int32_t ssw_tray_set_visual(uint32_t visual, uint32_t spinning);
int32_t ssw_tray_set_tooltip(const uint8_t *text, size_t len);
int32_t ssw_tray_set_menu(const uint8_t *model, size_t len);
int32_t ssw_tray_next_event(uint32_t *kind, uint32_t *tag);
/* Injects an app-menu event into the tray FIFO (wakes the same self-pipe). */
void ssw_tray_post_event(uint32_t kind, uint32_t tag);
/* Events dropped because the FIFO was full, since the tray opened. */
uint64_t ssw_tray_dropped_events(void);

/* App lifecycle. */
int32_t ssw_app_set_dock_visible(uint32_t visible);
int32_t ssw_app_activate(void);
int32_t ssw_app_menu_install(void);
/* Starts/stops the FSEvents profile/config/log watcher; events arrive as SSW_EVENT_FS. */
int32_t ssw_watch_start(const uint8_t *profiles, size_t profiles_len,
                        const uint8_t *active, size_t active_len,
                        const uint8_t *err, size_t err_len,
                        const uint8_t *acc, size_t acc_len);
void ssw_watch_stop(void);
uint32_t ssw_app_reduce_motion(void);
uint32_t ssw_app_dark_mode(void);
int32_t ssw_login_item_status(void);
int32_t ssw_login_item_set(uint32_t enabled);
size_t ssw_app_executable_path(uint8_t *out, size_t cap);

#endif
