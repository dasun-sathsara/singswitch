/* SingSwitch app-lifecycle calls (ARC only): Dock policy, activation, Reduce Motion, dark mode,
 * launch at login through SMAppService, and the executable path.
 *
 * Main thread only. NSApp is created on demand but never run here, and its delegate is pkg/ui's.
 */
#include "ssw_mac.h"

#import <AppKit/AppKit.h>
#import <ServiceManagement/ServiceManagement.h>
#import <limits.h>
#import <mach-o/dyld.h>
#import <stdlib.h>
#import <string.h>

#if !__has_feature(objc_arc)
#error "app_mac.m must be compiled with -fobjc-arc"
#endif

int32_t ssw_app_set_dock_visible(uint32_t visible) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    if (visible > 1u) return SSW_ERR_INVALID;
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSApplicationActivationPolicy policy = visible ? NSApplicationActivationPolicyRegular
                                                       : NSApplicationActivationPolicyAccessory;
        if (NSApp.activationPolicy == policy) return SSW_OK;
        return [NSApp setActivationPolicy:policy] ? SSW_OK : SSW_ERR_FAILED;
    }
}

/* Brings the app forward and makes its frontmost visible window key. Windows pkg/ui has
 * ordered out stay hidden: visibility belongs to the UI layer. */
int32_t ssw_app_activate(void) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    @autoreleasepool {
        [NSApplication sharedApplication];
        if (@available(macOS 14.0, *)) {
            [NSApp activate];
        } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
            [NSApp activateIgnoringOtherApps:YES];
#pragma clang diagnostic pop
        }
        NSWindow *target = NSApp.keyWindow;
        if (!target || !target.canBecomeKeyWindow) {
            target = nil;
            for (NSWindow *w in NSApp.orderedWindows) {
                if ((w.isVisible || w.isMiniaturized) && w.canBecomeKeyWindow) {
                    target = w;
                    break;
                }
            }
        }
        if (target) {
            if (target.isMiniaturized) [target deminiaturize:nil];
            [target makeKeyAndOrderFront:nil];
        }
        return SSW_OK;
    }
}

uint32_t ssw_app_reduce_motion(void) {
    if (![NSThread isMainThread]) return 0;
    @autoreleasepool {
        return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion ? 1u : 0u;
    }
}

uint32_t ssw_app_dark_mode(void) {
    if (![NSThread isMainThread]) return 0;
    @autoreleasepool {
        [NSApplication sharedApplication];
        NSAppearanceName best = [NSApp.effectiveAppearance bestMatchFromAppearancesWithNames:@[
            NSAppearanceNameAqua, NSAppearanceNameDarkAqua
        ]];
        return [best isEqualToString:NSAppearanceNameDarkAqua] ? 1u : 0u;
    }
}

/* SMAppService.mainAppService only describes a real .app bundle with an identifier; for a bare
 * binary it would register the wrong thing (or throw), so refuse up front. */
static bool running_from_app_bundle(void) {
    NSBundle *b = NSBundle.mainBundle;
    return b.bundleIdentifier.length > 0 && [b.bundlePath.pathExtension isEqualToString:@"app"];
}

int32_t ssw_login_item_status(void) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    @autoreleasepool {
        if (!running_from_app_bundle()) return SSW_ERR_UNBUNDLED;
        if (@available(macOS 13.0, *)) {
            switch (SMAppService.mainAppService.status) {
                case SMAppServiceStatusNotRegistered: return 0;
                case SMAppServiceStatusEnabled: return 1;
                case SMAppServiceStatusRequiresApproval: return 2;
                case SMAppServiceStatusNotFound: return 3;
            }
            return SSW_ERR_FAILED;
        }
        return SSW_ERR_UNSUPPORTED;
    }
}

int32_t ssw_login_item_set(uint32_t enabled) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    if (enabled > 1u) return SSW_ERR_INVALID;
    @autoreleasepool {
        if (!running_from_app_bundle()) return SSW_ERR_UNBUNDLED;
        if (@available(macOS 13.0, *)) {
            SMAppService *svc = SMAppService.mainAppService;
            NSError *err = nil;
            BOOL ok;
            if (enabled) {
                if (svc.status == SMAppServiceStatusEnabled) return SSW_OK;
                ok = [svc registerAndReturnError:&err];
            } else {
                if (svc.status == SMAppServiceStatusNotRegistered) return SSW_OK;
                ok = [svc unregisterAndReturnError:&err];
            }
            return ok ? SSW_OK : SSW_ERR_FAILED;
        }
        return SSW_ERR_UNSUPPORTED;
    }
}

/* Resolved (symlink-free) path of this executable; returns its byte length and copies up to
 * `cap` bytes. Returns 0 on failure. */
size_t ssw_app_executable_path(uint8_t *out, size_t cap) {
    if (![NSThread isMainThread]) return 0;
    if (cap > 0 && !out) return 0;
    char raw[PATH_MAX];
    uint32_t size = sizeof raw;
    if (_NSGetExecutablePath(raw, &size) != 0) return 0;
    char resolved[PATH_MAX];
    const char *path = realpath(raw, resolved) ? resolved : raw;
    size_t n = strlen(path);
    if (cap > 0) memcpy(out, path, n < cap ? n : cap);
    return n;
}
