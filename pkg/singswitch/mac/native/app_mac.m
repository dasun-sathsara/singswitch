/* SingSwitch app-lifecycle calls (ARC only): Dock policy, activation, Reduce Motion, dark mode,
 * launch at login through SMAppService, and the executable path.
 *
 * Main thread only. NSApp is created on demand but never run here, and its delegate is pkg/ui's.
 */
#include "ssw_mac.h"

#import <AppKit/AppKit.h>
#import <CoreServices/CoreServices.h>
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

/* App-menu commands are delivered through the tray FIFO (kind SSW_EVENT_APP_MENU) so the main
 * loop wakes on the existing self-pipe. Tag values match the app's menu command table. */
@interface SswAppMenuTarget : NSObject
- (void)menuAction:(NSMenuItem *)sender;
@end

@implementation SswAppMenuTarget
- (void)menuAction:(NSMenuItem *)sender {
    ssw_tray_post_event(SSW_EVENT_APP_MENU, (uint32_t)sender.tag);
}
@end

static NSMenu *g_installed_menu_bar = nil;
static SswAppMenuTarget *g_menu_target = nil;

static NSMenuItem *menu_row(NSString *title, uint32_t action, NSString *key, NSEventModifierFlags mods) {
    NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:title
                                                  action:@selector(menuAction:)
                                           keyEquivalent:key ? key : @""];
    item.target = g_menu_target;
    item.tag = (NSInteger)action;
    if (key.length > 0) item.keyEquivalentModifierMask = mods;
    return item;
}

/* Replaces pkg/ui's stock menu bar with the SingSwitch menus the Rust app installs
 * (SingSwitch, File, Connection, Edit, Window), keeping the stock Edit responder menu.
 * Safe to call repeatedly: once the installed bar is current it returns at once. */
int32_t ssw_app_menu_install(void) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    @autoreleasepool {
        NSMenu *old = NSApp.mainMenu;
        if (!old) return SSW_ERR_FAILED;
        if (g_installed_menu_bar == old) return SSW_OK;
        NSMenuItem *editTop = nil;
        NSMenu *edit = nil;
        for (NSMenuItem *top in old.itemArray) {
            if ([top.submenu.title isEqualToString:@"Edit"]) {
                editTop = top;
                edit = top.submenu;
                break;
            }
        }
        if (!edit || !editTop) return SSW_ERR_FAILED;
        /* The stock menu lacks the separator before Select All that gpui-kit's Edit menu has. */
        for (NSInteger i = 1; i < (NSInteger)edit.numberOfItems; i++) {
            NSMenuItem *cur = [edit itemAtIndex:i];
            NSMenuItem *prev = [edit itemAtIndex:i - 1];
            if ([cur.title isEqualToString:@"Select All"] && !prev.isSeparatorItem) {
                [edit insertItem:[NSMenuItem separatorItem] atIndex:i];
                break;
            }
        }
        if (!g_menu_target) g_menu_target = [[SswAppMenuTarget alloc] init];

        /* Mutate the existing bar in place and keep its Edit item: moving an NSMenu that is
         * already a submenu to a new NSMenuItem makes AppKit raise "already in a menu". */
        for (NSInteger i = (NSInteger)old.numberOfItems - 1; i >= 0; i--) {
            if ([old itemAtIndex:i] != editTop) [old removeItemAtIndex:i];
        }
        NSEventModifierFlags cmd = NSEventModifierFlagCommand;

        NSMenuItem *appTop = [[NSMenuItem alloc] init];
        NSMenu *appMenu = [[NSMenu alloc] initWithTitle:@"SingSwitch"];
        [appMenu addItem:menu_row(@"Open SingSwitch", 0u, nil, 0)];
        [appMenu addItem:menu_row(@"Settings...", 1u, @",", cmd)];
        [appMenu addItem:[NSMenuItem separatorItem]];
        [appMenu addItem:menu_row(@"Quit SingSwitch", 2u, @"q", cmd)];
        appTop.submenu = appMenu;

        NSMenuItem *fileTop = [[NSMenuItem alloc] init];
        NSMenu *fileMenu = [[NSMenu alloc] initWithTitle:@"File"];
        [fileMenu addItem:menu_row(@"New Profile...", 3u, @"n", cmd)];
        [fileMenu addItem:menu_row(@"Import Profile from URL...", 4u, @"i", cmd)];
        [fileMenu addItem:[NSMenuItem separatorItem]];
        [fileMenu addItem:menu_row(@"Edit Profile", 5u, @"e", cmd)];
        [fileMenu addItem:menu_row(@"Save Profile", 6u, @"s", cmd)];
        [fileMenu addItem:menu_row(@"Save & Reconnect", 7u, @"s", cmd | NSEventModifierFlagShift)];
        [fileMenu addItem:[NSMenuItem separatorItem]];
        NSString *backspace = [NSString stringWithFormat:@"%C", (unichar)8];
        [fileMenu addItem:menu_row(@"Delete Profile...", 8u, backspace, cmd)];
        [fileMenu addItem:[NSMenuItem separatorItem]];
        [fileMenu addItem:menu_row(@"Close Window", 9u, @"w", cmd)];
        fileTop.submenu = fileMenu;

        NSMenuItem *connTop = [[NSMenuItem alloc] init];
        NSMenu *connMenu = [[NSMenu alloc] initWithTitle:@"Connection"];
        [connMenu addItem:menu_row(@"Connect", 10u, nil, 0)];
        [connMenu addItem:menu_row(@"Disconnect", 11u, nil, 0)];
        [connMenu addItem:[NSMenuItem separatorItem]];
        [connMenu addItem:menu_row(@"Restart Service", 12u, nil, 0)];
        [connMenu addItem:menu_row(@"Sync Remote Profiles", 13u, nil, 0)];
        [connMenu addItem:menu_row(@"Refresh Public IP", 14u, @"r", cmd)];
        connTop.submenu = connMenu;

        [old insertItem:appTop atIndex:0];
        [old insertItem:fileTop atIndex:1];
        [old insertItem:connTop atIndex:2];

        NSMenuItem *winTop = [[NSMenuItem alloc] init];
        NSMenu *winMenu = [[NSMenu alloc] initWithTitle:@"Window"];
        [winMenu addItem:menu_row(@"Connections", 15u, @"1", cmd)];
        [winMenu addItem:menu_row(@"Logs", 16u, @"2", cmd)];
        [winMenu addItem:menu_row(@"Settings", 17u, @"3", cmd)];
        winTop.submenu = winMenu;
        [old addItem:winTop];

        [NSApp setMainMenu:old];
        [NSApp setWindowsMenu:nil];
        g_installed_menu_bar = old;
        return SSW_OK;
    }
}

/* FSEvents watcher over the profiles directory, active config parent, and log parents. Each
 * event posts SSW_EVENT_FS through the tray FIFO with SSW_FS_CONFIG / SSW_FS_LOGS bits so the
 * app wakes on the same self-pipe as every other background signal. The stream runs on the main
 * runloop; pkg/ui's event pump drains it without a second thread. */
static FSEventStreamRef g_watch_stream = NULL;
static NSString *g_watch_profiles = nil;
static NSString *g_watch_profiles_raw = nil;
static NSString *g_watch_active = nil;
static NSString *g_watch_active_raw = nil;
static NSString *g_watch_err = nil;
static NSString *g_watch_err_raw = nil;
static NSString *g_watch_acc = nil;
static NSString *g_watch_acc_raw = nil;

static NSString *watch_norm(NSString *path) {
    return path.stringByStandardizingPath.stringByResolvingSymlinksInPath;
}

/* An event path can arrive either as the watched spelling (e.g. /var/log/...) or resolved
 * (/private/var/log/...). Keep both spellings for each target, and compare a symlink path like
 * active config.json by its own name so replacing the symlink is an event on the config. */
static bool watch_path_is(NSString *path, NSString *raw_target, NSString *resolved_target) {
    if (!path) return false;
    NSString *std = path.stringByStandardizingPath;
    if (raw_target && [std isEqualToString:raw_target]) return true;
    return resolved_target && [std.stringByResolvingSymlinksInPath isEqualToString:resolved_target];
}

static bool watch_in_dir(NSString *path, NSString *raw_dir, NSString *resolved_dir) {
    if (!path) return false;
    return watch_path_is(path.stringByDeletingLastPathComponent, raw_dir, resolved_dir);
}

static void watch_callback(ConstFSEventStreamRef stream, void *info, size_t count,
                           void *paths, const FSEventStreamEventFlags flags[],
                           const FSEventStreamEventId ids[]) {
    (void)stream; (void)info; (void)flags; (void)ids;
    if (!g_watch_profiles_raw) return;
    char **items = (char **)paths;
    bool cfg = false;
    bool logs = false;
    for (size_t i = 0; i < count; i++) {
        if (!items[i]) continue;
        NSString *p = [NSString stringWithUTF8String:items[i]];
        if (!p) continue;
        if (watch_path_is(p, g_watch_err_raw, g_watch_err) ||
            watch_path_is(p, g_watch_acc_raw, g_watch_acc)) {
            logs = true;
        } else if (watch_path_is(p, g_watch_active_raw, g_watch_active) ||
                   watch_path_is(p, g_watch_profiles_raw, g_watch_profiles) ||
                   watch_in_dir(p, g_watch_profiles_raw, g_watch_profiles)) {
            cfg = true;
        }
    }
    if (cfg || logs) {
        uint32_t bits = (cfg ? SSW_FS_CONFIG : 0u) | (logs ? SSW_FS_LOGS : 0u);
        ssw_tray_post_event(SSW_EVENT_FS, bits);
    }
}

void ssw_watch_stop(void) {
    if (![NSThread isMainThread]) return;
    if (g_watch_stream) {
        FSEventStreamStop(g_watch_stream);
        FSEventStreamInvalidate(g_watch_stream);
        FSEventStreamRelease(g_watch_stream);
        g_watch_stream = NULL;
    }
    g_watch_profiles = nil;
    g_watch_profiles_raw = nil;
    g_watch_active = nil;
    g_watch_active_raw = nil;
    g_watch_err = nil;
    g_watch_err_raw = nil;
    g_watch_acc = nil;
    g_watch_acc_raw = nil;
}

static NSString *watch_str(const uint8_t *bytes, size_t len) {
    if (!bytes || len == 0u) return @"";
    return [[NSString alloc] initWithBytes:bytes length:len encoding:NSUTF8StringEncoding] ?: @"";
}

int32_t ssw_watch_start(const uint8_t *profiles, size_t profiles_len,
                        const uint8_t *active, size_t active_len,
                        const uint8_t *err, size_t err_len,
                        const uint8_t *acc, size_t acc_len) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    @autoreleasepool {
        ssw_watch_stop();
        g_watch_profiles_raw = watch_str(profiles, profiles_len).stringByStandardizingPath;
        g_watch_active_raw = watch_str(active, active_len).stringByStandardizingPath;
        g_watch_err_raw = watch_str(err, err_len).stringByStandardizingPath;
        g_watch_acc_raw = watch_str(acc, acc_len).stringByStandardizingPath;
        g_watch_profiles = watch_norm(g_watch_profiles_raw);
        g_watch_active = watch_norm(g_watch_active_raw);
        g_watch_err = watch_norm(g_watch_err_raw);
        g_watch_acc = watch_norm(g_watch_acc_raw);
        NSFileManager *fm = [NSFileManager defaultManager];
        NSMutableArray *roots = [NSMutableArray array];
        /* Derive parents before resolving symlinks: active config.json is itself a symlink into
         * the profiles directory, so resolving it first would watch profiles twice and miss the
         * parent directory where the symlink is replaced. */
        for (NSString *candidate in @[g_watch_profiles_raw,
                                      g_watch_active_raw.stringByDeletingLastPathComponent,
                                      g_watch_err_raw.stringByDeletingLastPathComponent,
                                      g_watch_acc_raw.stringByDeletingLastPathComponent]) {
            if (candidate.length == 0u) continue;
            NSString *dir = watch_norm(candidate);
            BOOL isDir = NO;
            if (![fm fileExistsAtPath:dir isDirectory:&isDir] || !isDir) continue;
            if (![roots containsObject:dir]) [roots addObject:dir];
        }
        if (roots.count == 0u) {
            ssw_watch_stop();
            return SSW_ERR_FAILED;
        }
        FSEventStreamContext ctx = {0, NULL, NULL, NULL, NULL};
        FSEventStreamCreateFlags flags = kFSEventStreamCreateFlagFileEvents |
                                         kFSEventStreamCreateFlagNoDefer |
                                         kFSEventStreamCreateFlagIgnoreSelf;
        FSEventStreamRef stream = FSEventStreamCreate(NULL, &watch_callback, &ctx,
                                                      (__bridge CFArrayRef)roots,
                                                      kFSEventStreamEventIdSinceNow,
                                                      0.15, flags);
        if (!stream) {
            ssw_watch_stop();
            return SSW_ERR_FAILED;
        }
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        FSEventStreamScheduleWithRunLoop(stream, CFRunLoopGetMain(), kCFRunLoopCommonModes);
#pragma clang diagnostic pop
        if (!FSEventStreamStart(stream)) {
            FSEventStreamInvalidate(stream);
            FSEventStreamRelease(stream);
            ssw_watch_stop();
            return SSW_ERR_FAILED;
        }
        g_watch_stream = stream;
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
