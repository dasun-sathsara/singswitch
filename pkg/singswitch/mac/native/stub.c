/* Non-macOS stubs so `blood check` and `blood test` link everywhere. Every call reports
 * SSW_ERR_UNSUPPORTED (or 0 for the boolean and length queries). */
#include "ssw_mac.h"

int32_t ssw_tray_open(void) { return SSW_ERR_UNSUPPORTED; }
void ssw_tray_close(void) {}
int32_t ssw_tray_set_visual(uint32_t visual, uint32_t spinning) {
    (void)visual;
    (void)spinning;
    return SSW_ERR_UNSUPPORTED;
}
int32_t ssw_tray_set_tooltip(const uint8_t *text, size_t len) {
    (void)text;
    (void)len;
    return SSW_ERR_UNSUPPORTED;
}
int32_t ssw_tray_set_menu(const uint8_t *model, size_t len) {
    (void)model;
    (void)len;
    return SSW_ERR_UNSUPPORTED;
}
int32_t ssw_tray_next_event(uint32_t *kind, uint32_t *tag) {
    if (kind) *kind = 0;
    if (tag) *tag = 0;
    return 0;
}
uint64_t ssw_tray_dropped_events(void) { return 0; }
int32_t ssw_app_set_dock_visible(uint32_t visible) {
    (void)visible;
    return SSW_ERR_UNSUPPORTED;
}
int32_t ssw_app_activate(void) { return SSW_ERR_UNSUPPORTED; }
uint32_t ssw_app_reduce_motion(void) { return 0; }
uint32_t ssw_app_dark_mode(void) { return 0; }
int32_t ssw_login_item_status(void) { return SSW_ERR_UNSUPPORTED; }
int32_t ssw_login_item_set(uint32_t enabled) {
    (void)enabled;
    return SSW_ERR_UNSUPPORTED;
}
size_t ssw_app_executable_path(uint8_t *out, size_t cap) {
    (void)out;
    (void)cap;
    return 0;
}
