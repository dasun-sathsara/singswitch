/* SingSwitch menu-bar tray (ARC only).
 *
 * One NSStatusItem with a native NSMenu (primary click opens it, as menu-bar extras do).
 * Icons are vector template NSImages transcribed from the Tabler SVG path strings by the tiny
 * path parser below, so AppKit tints them like any other menu-bar extra.
 *
 * The "probing" spin is a Core Animation keyframe track on a sublayer of the status button:
 * the render server steps the 42 frames, so a busy main thread (or an open menu, which runs a
 * nested tracking loop) cannot stall or jitter it. The button keeps a transparent image of the
 * same size so its width, layout, and highlight pill stay native.
 *
 * Clicks, menu open/close, appearance, and Reduce Motion changes land in a bounded FIFO and
 * a non-blocking self-pipe whose read end the Blood app registers with ui.app's Shell.fd.
 *
 * Coexistence with pkg/ui's shell: never [NSApp run], never touch NSApp.delegate, main thread
 * only. Everything here runs from pkg/ui's nextEventMatchingMask: pump.
 */
#include "ssw_mac.h"

#import <AppKit/AppKit.h>
#import <QuartzCore/QuartzCore.h>
#import <errno.h>
#import <fcntl.h>
#import <math.h>
#import <stdbool.h>
#import <stdio.h>
#import <string.h>
#import <unistd.h>

#if !__has_feature(objc_arc)
#error "tray_mac.m must be compiled with -fobjc-arc"
#endif

/* ---------- SVG path data -> CGPath ---------------------------------------------------- */

typedef struct {
    const char *s;
    bool ok;
} SswPathScan;

static void scan_skip(SswPathScan *sc) {
    while (*sc->s == ' ' || *sc->s == ',' || *sc->s == '\t' || *sc->s == '\n' || *sc->s == '\r') sc->s++;
}

static bool scan_at_number(SswPathScan *sc) {
    scan_skip(sc);
    char c = *sc->s;
    return (c >= '0' && c <= '9') || c == '-' || c == '+' || c == '.';
}

/* SVG number grammar: sign, digits, one '.', optional exponent. "1.5.5" is two numbers. */
static double scan_number(SswPathScan *sc) {
    scan_skip(sc);
    const char *p = sc->s;
    const char *start = p;
    if (*p == '-' || *p == '+') p++;
    bool digits = false;
    while (*p >= '0' && *p <= '9') { p++; digits = true; }
    if (*p == '.') {
        p++;
        while (*p >= '0' && *p <= '9') { p++; digits = true; }
    }
    if (!digits) { sc->ok = false; return 0.0; }
    if (*p == 'e' || *p == 'E') {
        const char *q = p + 1;
        if (*q == '-' || *q == '+') q++;
        if (*q >= '0' && *q <= '9') {
            while (*q >= '0' && *q <= '9') q++;
            p = q;
        }
    }
    char buf[64];
    size_t n = (size_t)(p - start);
    if (n >= sizeof buf) { sc->ok = false; return 0.0; }
    memcpy(buf, start, n);
    buf[n] = 0;
    sc->s = p;
    return strtod(buf, NULL);
}

/* Arc flags are one character each and may be packed ("a1 1 0 011 1"). */
static int scan_flag(SswPathScan *sc) {
    scan_skip(sc);
    char c = *sc->s;
    if (c == '0' || c == '1') { sc->s++; return c - '0'; }
    sc->ok = false;
    return 0;
}

/* Endpoint-to-center arc conversion (SVG 1.1 F.6.5/F.6.6), appended as cubic Beziers of at
 * most a quarter turn each. */
static void path_arc(CGMutablePathRef path, double x1, double y1, double rx, double ry, double phi_deg,
                     int large, int sweep, double x2, double y2) {
    if (x1 == x2 && y1 == y2) return;
    rx = fabs(rx);
    ry = fabs(ry);
    if (rx == 0.0 || ry == 0.0) {
        CGPathAddLineToPoint(path, NULL, x2, y2);
        return;
    }
    double phi = phi_deg * M_PI / 180.0;
    double cphi = cos(phi), sphi = sin(phi);
    double dx = (x1 - x2) / 2.0, dy = (y1 - y2) / 2.0;
    double x1p = cphi * dx + sphi * dy;
    double y1p = -sphi * dx + cphi * dy;
    double lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
    if (lambda > 1.0) {
        double sl = sqrt(lambda);
        rx *= sl;
        ry *= sl;
    }
    double rx2 = rx * rx, ry2 = ry * ry;
    double num = rx2 * ry2 - rx2 * y1p * y1p - ry2 * x1p * x1p;
    double den = rx2 * y1p * y1p + ry2 * x1p * x1p;
    double coef = den > 0.0 ? sqrt(fmax(0.0, num / den)) : 0.0;
    if (large == sweep) coef = -coef;
    double cxp = coef * rx * y1p / ry;
    double cyp = -coef * ry * x1p / rx;
    double cx = cphi * cxp - sphi * cyp + (x1 + x2) / 2.0;
    double cy = sphi * cxp + cphi * cyp + (y1 + y2) / 2.0;
    double ux = (x1p - cxp) / rx, uy = (y1p - cyp) / ry;
    double vx = (-x1p - cxp) / rx, vy = (-y1p - cyp) / ry;
    double theta = atan2(uy, ux);
    double delta = atan2(ux * vy - uy * vx, ux * vx + uy * vy);
    if (!sweep && delta > 0.0) delta -= 2.0 * M_PI;
    else if (sweep && delta < 0.0) delta += 2.0 * M_PI;
    int segs = (int)ceil(fabs(delta) / (M_PI / 2.0) - 1e-9);
    if (segs < 1) segs = 1;
    double step = delta / segs;
    double t = 4.0 / 3.0 * tan(step / 4.0);
    for (int i = 0; i < segs; i++) {
        double a1 = theta + step * i, a2 = a1 + step;
        double c1 = cos(a1), s1 = sin(a1), c2 = cos(a2), s2 = sin(a2);
        double ex[3] = { c1 - t * s1, c2 + t * s2, c2 };
        double ey[3] = { s1 + t * c1, s2 - t * c2, s2 };
        CGPoint pt[3];
        for (int k = 0; k < 3; k++) {
            pt[k] = CGPointMake(cx + cphi * rx * ex[k] - sphi * ry * ey[k],
                                cy + sphi * rx * ex[k] + cphi * ry * ey[k]);
        }
        if (i == segs - 1) pt[2] = CGPointMake(x2, y2);
        CGPathAddCurveToPoint(path, NULL, pt[0].x, pt[0].y, pt[1].x, pt[1].y, pt[2].x, pt[2].y);
    }
}

/* Parses M/m L/l H/h V/v A/a Z/z path data. Returns NULL on malformed input. */
static CGPathRef ssw_path_from_svg(const char *d) {
    CGMutablePathRef path = CGPathCreateMutable();
    SswPathScan sc = { .s = d, .ok = true };
    double cx = 0, cy = 0, sx = 0, sy = 0;
    bool has_point = false;
    char cmd = 0;
    for (;;) {
        scan_skip(&sc);
        if (*sc.s == 0) break;
        char c = *sc.s;
        if ((c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z')) {
            cmd = c;
            sc.s++;
        } else if (cmd == 0 || cmd == 'Z' || cmd == 'z') {
            sc.ok = false;
            break;
        }
        bool rel = cmd >= 'a';
        switch (cmd) {
            case 'M': case 'm': {
                double x = scan_number(&sc), y = scan_number(&sc);
                if (!sc.ok) break;
                if (rel && has_point) { x += cx; y += cy; }
                CGPathMoveToPoint(path, NULL, x, y);
                cx = sx = x;
                cy = sy = y;
                has_point = true;
                /* Extra coordinate pairs after a moveto are implicit linetos. */
                cmd = rel ? 'l' : 'L';
                break;
            }
            case 'L': case 'l': {
                double x = scan_number(&sc), y = scan_number(&sc);
                if (!sc.ok || !has_point) { sc.ok = false; break; }
                if (rel) { x += cx; y += cy; }
                CGPathAddLineToPoint(path, NULL, x, y);
                cx = x;
                cy = y;
                break;
            }
            case 'H': case 'h': {
                double x = scan_number(&sc);
                if (!sc.ok || !has_point) { sc.ok = false; break; }
                if (rel) x += cx;
                CGPathAddLineToPoint(path, NULL, x, cy);
                cx = x;
                break;
            }
            case 'V': case 'v': {
                double y = scan_number(&sc);
                if (!sc.ok || !has_point) { sc.ok = false; break; }
                if (rel) y += cy;
                CGPathAddLineToPoint(path, NULL, cx, y);
                cy = y;
                break;
            }
            case 'A': case 'a': {
                double rx = scan_number(&sc), ry = scan_number(&sc), rot = scan_number(&sc);
                int large = scan_flag(&sc), sweep = scan_flag(&sc);
                double x = scan_number(&sc), y = scan_number(&sc);
                if (!sc.ok || !has_point) { sc.ok = false; break; }
                if (rel) { x += cx; y += cy; }
                path_arc(path, cx, cy, rx, ry, rot, large, sweep, x, y);
                cx = x;
                cy = y;
                break;
            }
            case 'Z': case 'z':
                if (!has_point) { sc.ok = false; break; }
                CGPathCloseSubpath(path);
                cx = sx;
                cy = sy;
                break;
            default:
                sc.ok = false;
                break;
        }
        if (!sc.ok) break;
        /* After a command, either another command letter or more numbers (a repeat) follow. */
        if ((cmd == 'Z' || cmd == 'z') && scan_at_number(&sc)) { sc.ok = false; break; }
    }
    if (!sc.ok) {
        CGPathRelease(path);
        return NULL;
    }
    return path;
}

/* ---------- Icon artwork ---------------------------------------------------------------- */

/* All shapes live in a 24x24 viewBox, stroke 1.7, round caps and joins (Tabler conventions). */
#define SSW_VIEWBOX 24.0
#define SSW_STROKE 1.7
#define SSW_ICON_PT 18.0
#define SSW_SPIN_FRAMES 240
#define SSW_SPIN_SECONDS 2.18

typedef struct {
    CGPathRef path;
    CGFloat opacity;
} SswStroke;

typedef struct {
    SswStroke strokes[12];
    size_t count;
} SswArt;

static void art_add(SswArt *art, const char *d, CGFloat opacity) {
    if (art->count >= sizeof art->strokes / sizeof art->strokes[0]) return;
    CGPathRef p = ssw_path_from_svg(d);
    if (!p) return;
    art->strokes[art->count++] = (SswStroke){ .path = p, .opacity = opacity };
}

static void art_free(SswArt *art) {
    for (size_t i = 0; i < art->count; i++) CGPathRelease(art->strokes[i].path);
    art->count = 0;
}

/* Rim and latitudes shared by Transitioning, Broken, and every spin frame
 * (`globe_svg` in the Rust app; the <circle r=9> is written as two arcs). */
static void art_globe(SswArt *art) {
    art_add(art, "M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0", 1.0);
    art_add(art, "M3.6 9h16.8m-16.8 6h16.8", 1.0);
}

static void art_for_visual(uint32_t visual, SswArt *art) {
    art->count = 0;
    switch (visual) {
        case SSW_VISUAL_CONNECTED: /* world-check.svg */
            art_add(art, "M20.946 12.99a9 9 0 1 0 -9.46 7.995", 1.0);
            art_add(art, "M3.6 9h16.8", 1.0);
            art_add(art, "M3.6 15h13.9", 1.0);
            art_add(art, "M11.5 3a17 17 0 0 0 0 18", 1.0);
            art_add(art, "M12.5 3a16.997 16.997 0 0 1 2.311 12.001", 1.0);
            art_add(art, "M14.625 19.125l2.25 2.25l4.5 -4.5", 1.0);
            break;
        case SSW_VISUAL_TRANSITIONING:
        case SSW_VISUAL_BROKEN: /* steady_globe */
            art_globe(art);
            art_add(art, "M11.5 3a17 17 0 0 0 0 18m1-18a17 17 0 0 1 0 18", 1.0);
            art_add(art, visual == SSW_VISUAL_BROKEN ? "M21.5 15.5v3m0 3v.1" : "M10 1.1h4", 1.0);
            break;
        default: /* world.svg */
            art_add(art, "M3 12a9 9 0 1 0 18 0a9 9 0 0 0 -18 0", 1.0);
            art_add(art, "M3.6 9h16.8", 1.0);
            art_add(art, "M3.6 15h16.8", 1.0);
            art_add(art, "M11.5 3a17 17 0 0 0 0 18", 1.0);
            art_add(art, "M12.5 3a17 17 0 0 1 0 18", 1.0);
            break;
    }
}

/* `spin_svg(phase)`: four meridians as half-ellipses, drawn only on the near side (cos > 0),
 * with the one nearest the rim blended in by smoothstep(min(cos / 0.35, 1)). Uses f32 math and
 * 3-decimal text like the Rust original so the frames match it. */
static void art_for_spin(float phase, SswArt *art) {
    art->count = 0;
    art_globe(art);
    for (int meridian = 0; meridian < 4; meridian++) {
        float angle = phase + (float)M_PI_2 * (float)meridian;
        float depth = cosf(angle);
        if (depth <= 0.0f) continue;
        float x = sinf(angle) * 9.0f;
        char d[64];
        if (fabsf(x) < 0.05f) {
            art_add(art, "M12 3v18", 1.0);
            continue;
        }
        int sweep = x > 0.0f ? 1 : 0;
        float t = fminf(depth / 0.35f, 1.0f);
        float opacity = t * t * (3.0f - 2.0f * t);
        snprintf(d, sizeof d, "M12 3a%.3f 9 0 0 %d 0 18", (double)fabsf(x), sweep);
        char op[16];
        snprintf(op, sizeof op, "%.3f", (double)opacity);
        art_add(art, d, (CGFloat)strtod(op, NULL));
    }
}

/* Draws `art` into a y-down context whose icon square is `side` units wide at the origin.
 * Strokes are opaque inside a transparency layer so overlapping paths do not compound alpha:
 * the result is a coverage mask times `color`, which is what template tinting does. */
static void art_draw(CGContextRef ctx, const SswArt *art, CGFloat side, CGColorRef color, CGFloat alpha) {
    CGContextSaveGState(ctx);
    CGContextScaleCTM(ctx, side / SSW_VIEWBOX, side / SSW_VIEWBOX);
    CGContextSetLineWidth(ctx, SSW_STROKE);
    CGContextSetLineCap(ctx, kCGLineCapRound);
    CGContextSetLineJoin(ctx, kCGLineJoinRound);
    CGContextSetStrokeColorWithColor(ctx, color);
    CGContextSetAlpha(ctx, alpha);
    CGContextBeginTransparencyLayer(ctx, NULL);
    for (size_t i = 0; i < art->count; i++) {
        CGContextSetAlpha(ctx, art->strokes[i].opacity);
        CGContextAddPath(ctx, art->strokes[i].path);
        CGContextStrokePath(ctx);
    }
    CGContextEndTransparencyLayer(ctx);
    CGContextRestoreGState(ctx);
}

static NSString *description_for_visual(uint32_t visual) {
    switch (visual) {
        case SSW_VISUAL_CONNECTED: return @"Proxy connected";
        case SSW_VISUAL_TRANSITIONING: return @"Proxy updating";
        case SSW_VISUAL_BROKEN: return @"Proxy connection issue";
        default: return @"Proxy disconnected";
    }
}

static NSImage *template_image(uint32_t visual) {
    NSImage *img = [NSImage imageWithSize:NSMakeSize(SSW_ICON_PT, SSW_ICON_PT)
                                  flipped:YES
                           drawingHandler:^BOOL(NSRect rect) {
        (void)rect;
        CGContextRef ctx = NSGraphicsContext.currentContext.CGContext;
        if (!ctx) return NO;
        SswArt art;
        art_for_visual(visual, &art);
        CGColorRef black = CGColorGetConstantColor(kCGColorBlack);
        art_draw(ctx, &art, SSW_ICON_PT, black, 1.0);
        art_free(&art);
        return YES;
    }];
    img.template = YES;
    img.accessibilityDescription = description_for_visual(visual);
    return img;
}

/* Same size as the real icons so the status item keeps its width and highlight pill. */
static NSImage *blank_image(void) {
    NSImage *img = [NSImage imageWithSize:NSMakeSize(SSW_ICON_PT, SSW_ICON_PT)
                                  flipped:YES
                           drawingHandler:^BOOL(NSRect rect) {
        (void)rect;
        return YES;
    }];
    img.template = YES;
    img.accessibilityDescription = description_for_visual(SSW_VISUAL_TRANSITIONING);
    return img;
}

/* Renders one spin frame at `px` pixels square, tinted with `color` (sRGB). */
static CGImageRef render_spin_frame(int frame, size_t px, CGColorRef color, CGFloat alpha) {
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGContextRef ctx = CGBitmapContextCreate(NULL, px, px, 8, 0, cs,
                                             kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Host);
    CGColorSpaceRelease(cs);
    if (!ctx) return NULL;
    CGContextSetShouldAntialias(ctx, true);
    CGContextSetInterpolationQuality(ctx, kCGInterpolationHigh);
    /* Bitmap contexts are y-up; flip so SVG coordinates (y-down) land upright. */
    CGContextTranslateCTM(ctx, 0, (CGFloat)px);
    CGContextScaleCTM(ctx, 1, -1);
    SswArt art;
    float phase = (float)M_PI_2 * (float)frame / (float)SSW_SPIN_FRAMES;
    art_for_spin(phase, &art);
    art_draw(ctx, &art, (CGFloat)px, color, alpha);
    art_free(&art);
    CGImageRef img = CGBitmapContextCreateImage(ctx);
    CGContextRelease(ctx);
    return img;
}

/* ---------- Event FIFO and self-pipe ---------------------------------------------------- */

typedef struct {
    uint32_t kind;
    uint32_t tag;
} SswEvent;

/* Main-thread only, like every entry point, so no lock is needed. */
static SswEvent g_queue[SSW_EVENT_QUEUE_CAP];
static uint32_t g_queue_head;
static uint32_t g_queue_len;
static uint64_t g_dropped;
static int g_pipe_read = -1;
static int g_pipe_write = -1;
static bool g_pipe_signaled;

static bool set_fd_flags(int fd) {
    int fl = fcntl(fd, F_GETFL);
    if (fl < 0 || fcntl(fd, F_SETFL, fl | O_NONBLOCK) < 0) return false;
    int fdf = fcntl(fd, F_GETFD);
    return fdf >= 0 && fcntl(fd, F_SETFD, fdf | FD_CLOEXEC) >= 0;
}

static bool pipe_open(void) {
    int fds[2];
    if (pipe(fds) != 0) return false;
    if (!set_fd_flags(fds[0]) || !set_fd_flags(fds[1])) {
        close(fds[0]);
        close(fds[1]);
        return false;
    }
    g_pipe_read = fds[0];
    g_pipe_write = fds[1];
    g_pipe_signaled = false;
    return true;
}

static void pipe_close(void) {
    if (g_pipe_read >= 0) close(g_pipe_read);
    if (g_pipe_write >= 0) close(g_pipe_write);
    g_pipe_read = g_pipe_write = -1;
    g_pipe_signaled = false;
}

static void pipe_drain(void) {
    if (g_pipe_read < 0) return;
    uint8_t buf[64];
    for (;;) {
        ssize_t n = read(g_pipe_read, buf, sizeof buf);
        if (n > 0) continue;
        if (n < 0 && errno == EINTR) continue;
        break;
    }
    g_pipe_signaled = false;
}

static void queue_push(uint32_t kind, uint32_t tag) {
    if (g_pipe_write < 0) return;
    if (g_queue_len == SSW_EVENT_QUEUE_CAP) {
        g_queue_head = (g_queue_head + 1u) % SSW_EVENT_QUEUE_CAP;
        g_queue_len--;
        g_dropped++;
    }
    g_queue[(g_queue_head + g_queue_len) % SSW_EVENT_QUEUE_CAP] = (SswEvent){ kind, tag };
    g_queue_len++;
    /* One byte per drain cycle is enough: the read end stays readable until next_event
     * empties the queue. A full pipe (EAGAIN) also means a wake is already pending. */
    if (!g_pipe_signaled) {
        uint8_t b = 1;
        ssize_t n;
        do { n = write(g_pipe_write, &b, 1); } while (n < 0 && errno == EINTR);
        g_pipe_signaled = true;
    }
}

static void queue_reset(void) {
    g_queue_head = 0;
    g_queue_len = 0;
    g_dropped = 0;
}

/* ---------- Menu model ------------------------------------------------------------------ */

@interface SswMenuNode : NSObject
@property (nonatomic) char kind;
@property (nonatomic) uint32_t tag;
@property (nonatomic) uint32_t flags;
@property (nonatomic, copy) NSString *title;
@property (nonatomic, strong) NSMutableArray<SswMenuNode *> *children;
@end

@implementation SswMenuNode
@end

static bool parse_u32(const uint8_t *p, size_t n, uint32_t *out) {
    if (n == 0 || n > 10) return false;
    uint64_t v = 0;
    for (size_t i = 0; i < n; i++) {
        if (p[i] < '0' || p[i] > '9') return false;
        v = v * 10u + (uint64_t)(p[i] - '0');
    }
    if (v > UINT32_MAX) return false;
    *out = (uint32_t)v;
    return true;
}

/* Parses `depth\tkind\ttag\tflags\ttitle\n` lines into a tree. Children of an `m` line follow
 * it at depth + 1. Returns nil (and leaves the current menu alone) on any malformed line. */
static NSMutableArray<SswMenuNode *> *parse_menu_model(const uint8_t *model, size_t len, NSMutableString *shape) {
    NSMutableArray<SswMenuNode *> *root = [NSMutableArray array];
    NSMutableArray<NSMutableArray<SswMenuNode *> *> *stack = [NSMutableArray arrayWithObject:root];
    size_t pos = 0;
    uint32_t count = 0;
    while (pos < len) {
        const uint8_t *nl = memchr(model + pos, '\n', len - pos);
        size_t end = nl ? (size_t)(nl - model) : len;
        const uint8_t *line = model + pos;
        size_t line_len = end - pos;
        pos = end + 1;
        /* Four tab-terminated fields, then the title (which may not contain a tab). */
        const uint8_t *field[5];
        size_t field_len[5];
        size_t start = 0;
        for (int f = 0; f < 4; f++) {
            const uint8_t *tab = start <= line_len ? memchr(line + start, '\t', line_len - start) : NULL;
            if (!tab) return nil;
            size_t at = (size_t)(tab - line);
            field[f] = line + start;
            field_len[f] = at - start;
            start = at + 1;
        }
        field[4] = line + start;
        field_len[4] = line_len - start;
        if (memchr(field[4], '\t', field_len[4]) != NULL) return nil;
        uint32_t depth = 0, tag = 0, flags = 0;
        if (!parse_u32(field[0], field_len[0], &depth) || !parse_u32(field[2], field_len[2], &tag) ||
            !parse_u32(field[3], field_len[3], &flags) || field_len[1] != 1) {
            return nil;
        }
        char kind = (char)field[1][0];
        if (kind != 'i' && kind != 's' && kind != 'h' && kind != 'm') return nil;
        if (depth >= SSW_MAX_MENU_DEPTH || depth >= stack.count) return nil;
        if (++count > SSW_MAX_MENU_ITEMS) return nil;
        NSString *title = @"";
        if (field_len[4] > 0) {
            title = [[NSString alloc] initWithBytes:field[4] length:field_len[4] encoding:NSUTF8StringEncoding];
            if (!title) return nil;
        }
        while (stack.count > depth + 1) [stack removeLastObject];
        SswMenuNode *node = [SswMenuNode new];
        node.kind = kind;
        node.tag = tag;
        node.flags = flags;
        node.title = title;
        [stack[depth] addObject:node];
        [shape appendFormat:@"%u%c,", depth, kind];
        if (kind == 'm') {
            node.children = [NSMutableArray array];
            [stack addObject:node.children];
        }
    }
    return root;
}

/* ---------- Tray controller ------------------------------------------------------------- */

static void *const kAppAppearanceCtx = (void *)&kAppAppearanceCtx;
static void *const kButtonAppearanceCtx = (void *)&kButtonAppearanceCtx;

static bool appearance_is_dark(NSAppearance *appearance) {
    NSAppearanceName best = [appearance bestMatchFromAppearancesWithNames:@[
        NSAppearanceNameAqua, NSAppearanceNameDarkAqua
    ]];
    return [best isEqualToString:NSAppearanceNameDarkAqua];
}

static bool reduce_motion_now(void) {
    return NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceMotion;
}

@interface SswTray : NSObject <NSMenuDelegate>
@property (nonatomic, strong) NSStatusItem *item;
@property (nonatomic, strong) NSMenu *menu;
@property (nonatomic, strong) NSArray *images; /* template NSImage per visual */
@property (nonatomic, strong) NSImage *blank;
@property (nonatomic) uint32_t visual;
@property (nonatomic) bool spinning;
@property (nonatomic) bool menuOpen;
@property (nonatomic) bool lastDark;
@property (nonatomic) bool lastReduceMotion;
@property (nonatomic, copy) NSString *menuShape;
@property (nonatomic, strong) NSMutableArray<SswMenuNode *> *pendingMenu;
@property (nonatomic, copy) NSString *pendingShape;
@property (nonatomic) bool applyScheduled;
@property (nonatomic, strong) CALayer *spinLayer;
@property (nonatomic, strong) NSArray *spinFrames;
@property (nonatomic, copy) NSString *spinFramesKey;
@property (nonatomic) CFTimeInterval spinBegin;
@property (nonatomic, strong) NSMutableArray *observerTokens;
@property (nonatomic, strong) NSMutableArray *workspaceTokens;
@property (nonatomic) bool observingKVO;
@end

@implementation SswTray

- (instancetype)init {
    self = [super init];
    if (!self) return nil;
    NSMutableArray *imgs = [NSMutableArray arrayWithCapacity:4];
    for (uint32_t v = 0; v < 4; v++) [imgs addObject:template_image(v)];
    _images = imgs;
    _blank = blank_image();
    _visual = SSW_VISUAL_DISCONNECTED;
    _observerTokens = [NSMutableArray array];
    _workspaceTokens = [NSMutableArray array];
    _menuShape = @"";
    return self;
}

- (bool)install {
    NSStatusItem *item = [NSStatusBar.systemStatusBar statusItemWithLength:NSVariableStatusItemLength];
    if (!item || !item.button) return false;
    self.item = item;
    NSStatusBarButton *button = item.button;
    button.image = self.images[self.visual];
    button.imagePosition = NSImageOnly;

    NSMenu *menu = [[NSMenu alloc] initWithTitle:@""];
    menu.autoenablesItems = NO;
    menu.delegate = self;
    self.menu = menu;
    item.menu = menu;

    self.lastDark = appearance_is_dark(NSApp.effectiveAppearance);
    self.lastReduceMotion = reduce_motion_now();
    [NSApp addObserver:self forKeyPath:@"effectiveAppearance" options:NSKeyValueObservingOptionNew context:kAppAppearanceCtx];
    [button addObserver:self forKeyPath:@"effectiveAppearance" options:NSKeyValueObservingOptionNew context:kButtonAppearanceCtx];
    self.observingKVO = true;

    __weak SswTray *weak = self;
    NSOperationQueue *main = NSOperationQueue.mainQueue;
    NSNotificationCenter *ws = NSWorkspace.sharedWorkspace.notificationCenter;
    [self.workspaceTokens addObject:[ws addObserverForName:NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification
                                                    object:nil
                                                     queue:main
                                                usingBlock:^(NSNotification *note) {
        (void)note;
        [weak reduceMotionChanged];
    }]];
    NSNotificationCenter *nc = NSNotificationCenter.defaultCenter;
    void (^windowChanged)(NSNotification *) = ^(NSNotification *note) {
        SswTray *me = weak;
        if (me && note.object == me.item.button.window) [me refreshVisual];
    };
    [self.observerTokens addObject:[nc addObserverForName:NSWindowDidChangeBackingPropertiesNotification
                                                   object:nil queue:main usingBlock:windowChanged]];
    [self.observerTokens addObject:[nc addObserverForName:NSWindowDidChangeScreenNotification
                                                   object:nil queue:main usingBlock:windowChanged]];
    button.postsFrameChangedNotifications = YES;
    [self.observerTokens addObject:[nc addObserverForName:NSViewFrameDidChangeNotification
                                                   object:button queue:main usingBlock:^(NSNotification *note) {
        (void)note;
        [weak layoutSpinLayer];
    }]];
    return true;
}

- (void)uninstall {
    if (self.menuOpen) [self.menu cancelTrackingWithoutAnimation];
    [NSObject cancelPreviousPerformRequestsWithTarget:self];
    self.pendingMenu = nil;
    self.pendingShape = nil;
    self.applyScheduled = false;
    self.menuOpen = false;
    [self stopSpin];
    NSStatusBarButton *button = self.item.button;
    if (self.observingKVO) {
        [NSApp removeObserver:self forKeyPath:@"effectiveAppearance" context:kAppAppearanceCtx];
        [button removeObserver:self forKeyPath:@"effectiveAppearance" context:kButtonAppearanceCtx];
        self.observingKVO = false;
    }
    for (id token in self.observerTokens) [NSNotificationCenter.defaultCenter removeObserver:token];
    for (id token in self.workspaceTokens) [NSWorkspace.sharedWorkspace.notificationCenter removeObserver:token];
    [self.observerTokens removeAllObjects];
    [self.workspaceTokens removeAllObjects];
    self.menu.delegate = nil;
    if (self.item) [NSStatusBar.systemStatusBar removeStatusItem:self.item];
    self.item = nil;
    self.menu = nil;
}

- (void)observeValueForKeyPath:(NSString *)keyPath
                      ofObject:(id)object
                        change:(NSDictionary<NSKeyValueChangeKey, id> *)change
                       context:(void *)context {
    if (context == kAppAppearanceCtx) {
        bool dark = appearance_is_dark(NSApp.effectiveAppearance);
        if (dark != self.lastDark) {
            self.lastDark = dark;
            queue_push(SSW_EVENT_APPEARANCE, dark ? 1u : 0u);
        }
    } else if (context == kButtonAppearanceCtx) {
        /* The menu bar can be dark while the app is light (wallpaper tinting), so frames follow
         * the button's own appearance. */
        [self refreshVisual];
    } else {
        [super observeValueForKeyPath:keyPath ofObject:object change:change context:context];
    }
}

- (void)reduceMotionChanged {
    bool reduce = reduce_motion_now();
    if (reduce == self.lastReduceMotion) return;
    self.lastReduceMotion = reduce;
    queue_push(SSW_EVENT_REDUCE_MOTION, reduce ? 1u : 0u);
    [self refreshVisual];
}

- (void)setVisual:(uint32_t)visual spinning:(bool)spinning {
    self.visual = visual;
    self.spinning = spinning && visual == SSW_VISUAL_TRANSITIONING;
    [self refreshVisual];
}

- (void)refreshVisual {
    if (!self.item) return;
    if (self.spinning && !reduce_motion_now()) {
        [self startSpin];
    } else {
        [self stopSpin];
        NSImage *img = self.images[self.visual];
        if (self.item.button.image != img) self.item.button.image = img;
    }
}

/* ---- Spin animation ---- */

- (CGFloat)backingScale {
    CGFloat scale = self.item.button.window.backingScaleFactor;
    if (scale <= 0) scale = NSScreen.mainScreen.backingScaleFactor;
    return scale > 0 ? scale : 2.0;
}

- (void)renderFramesIfNeeded:(CGFloat)scale {
    NSStatusBarButton *button = self.item.button;
    NSAppearance *appearance = button.effectiveAppearance;
    NSString *key = [NSString stringWithFormat:@"%@@%.2f", appearance.name, scale];
    if (self.spinFrames && [self.spinFramesKey isEqualToString:key]) return;
    __block CGFloat red = 0, green = 0, blue = 0, alpha = 1;
    void (^resolve)(void) = ^{
        NSColor *c = [NSColor.labelColor colorUsingColorSpace:NSColorSpace.sRGBColorSpace];
        if (c) [c getRed:&red green:&green blue:&blue alpha:&alpha];
    };
    if (@available(macOS 11.0, *)) {
        [appearance performAsCurrentDrawingAppearance:resolve];
    } else {
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        NSAppearance *prev = NSAppearance.currentAppearance;
        NSAppearance.currentAppearance = appearance;
        resolve();
        NSAppearance.currentAppearance = prev;
#pragma clang diagnostic pop
    }
    CGFloat comps[4] = { red, green, blue, alpha };
    CGColorSpaceRef cs = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
    CGFloat opaque[4] = { comps[0], comps[1], comps[2], 1.0 };
    CGColorRef color = CGColorCreate(cs, opaque);
    CGColorSpaceRelease(cs);
    size_t px = (size_t)lround(SSW_ICON_PT * scale);
    NSMutableArray *frames = [NSMutableArray arrayWithCapacity:SSW_SPIN_FRAMES];
    for (int i = 0; i < SSW_SPIN_FRAMES; i++) {
        CGImageRef img = render_spin_frame(i, px, color, comps[3]);
        if (!img) break;
        [frames addObject:(__bridge_transfer id)img];
    }
    CGColorRelease(color);
    if (frames.count != SSW_SPIN_FRAMES) return;
    self.spinFrames = frames;
    self.spinFramesKey = key;
    [self.spinLayer removeAnimationForKey:@"spin"];
}

- (void)layoutSpinLayer {
    CALayer *layer = self.spinLayer;
    NSStatusBarButton *button = self.item.button;
    if (!layer || !button) return;
    CGFloat scale = [self backingScale];
    NSRect r = [button.cell imageRectForBounds:button.bounds];
    /* Center on the image rect, snapped to device pixels so the frames stay crisp. */
    CGFloat x = round((NSMidX(r) - SSW_ICON_PT / 2.0) * scale) / scale;
    CGFloat y = round((NSMidY(r) - SSW_ICON_PT / 2.0) * scale) / scale;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    layer.frame = CGRectMake(x, y, SSW_ICON_PT, SSW_ICON_PT);
    layer.contentsScale = scale;
    [CATransaction commit];
}

- (void)startSpin {
    NSStatusBarButton *button = self.item.button;
    CGFloat scale = [self backingScale];
    [self renderFramesIfNeeded:scale];
    if (!self.spinFrames) {
        /* Frame rendering failed: fall back to the static icon rather than show nothing. */
        button.image = self.images[SSW_VISUAL_TRANSITIONING];
        return;
    }
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    if (!self.spinLayer) {
        button.wantsLayer = YES;
        CALayer *layer = [CALayer layer];
        layer.contentsGravity = kCAGravityResizeAspect;
        layer.zPosition = 1;
        layer.actions = @{ @"contents": [NSNull null], @"position": [NSNull null], @"bounds": [NSNull null],
                           @"hidden": [NSNull null], @"opacity": [NSNull null] };
        self.spinLayer = layer;
        self.spinBegin = CACurrentMediaTime();
        [button.layer addSublayer:layer];
    }
    if (button.image != self.blank) button.image = self.blank;
    self.spinLayer.contents = self.spinFrames[0];
    [self layoutSpinLayer];
    if (![self.spinLayer animationForKey:@"spin"]) {
        CAKeyframeAnimation *anim = [CAKeyframeAnimation animationWithKeyPath:@"contents"];
        anim.values = self.spinFrames;
        NSMutableArray *times = [NSMutableArray arrayWithCapacity:SSW_SPIN_FRAMES + 1];
        for (int i = 0; i <= SSW_SPIN_FRAMES; i++) [times addObject:@((double)i / SSW_SPIN_FRAMES)];
        anim.keyTimes = times; /* discrete mode: one more key time than values */
        anim.calculationMode = kCAAnimationDiscrete;
        anim.duration = SSW_SPIN_SECONDS;
        anim.repeatCount = HUGE_VALF;
        anim.removedOnCompletion = NO;
        /* Keep the phase when frames are re-rendered (appearance or scale change). */
        anim.beginTime = [self.spinLayer convertTime:self.spinBegin fromLayer:nil];
        anim.fillMode = kCAFillModeBoth;
        [self.spinLayer addAnimation:anim forKey:@"spin"];
    }
    [CATransaction commit];
}

- (void)stopSpin {
    if (!self.spinLayer) return;
    [CATransaction begin];
    [CATransaction setDisableActions:YES];
    [self.spinLayer removeAllAnimations];
    [self.spinLayer removeFromSuperlayer];
    [CATransaction commit];
    self.spinLayer = nil;
}

/* ---- Menu ---- */

- (void)itemClicked:(NSMenuItem *)sender {
    queue_push(SSW_EVENT_CLICKED, (uint32_t)sender.tag);
}

- (NSMenuItem *)makeItem:(SswMenuNode *)node {
    switch (node.kind) {
        case 's':
            return [NSMenuItem separatorItem];
        case 'h': {
            if (@available(macOS 14.0, *)) {
                return [NSMenuItem sectionHeaderWithTitle:node.title];
            }
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:node.title action:nil keyEquivalent:@""];
            item.enabled = NO;
            return item;
        }
        case 'm': {
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:node.title action:nil keyEquivalent:@""];
            NSMenu *sub = [[NSMenu alloc] initWithTitle:node.title];
            sub.autoenablesItems = NO;
            for (SswMenuNode *child in node.children) [sub addItem:[self makeItem:child]];
            item.submenu = sub;
            item.enabled = (node.flags & SSW_MENU_FLAG_DISABLED) == 0;
            return item;
        }
        default: {
            NSMenuItem *item = [[NSMenuItem alloc] initWithTitle:node.title
                                                          action:@selector(itemClicked:)
                                                   keyEquivalent:@""];
            item.target = self;
            item.tag = (NSInteger)node.tag;
            item.enabled = (node.flags & SSW_MENU_FLAG_DISABLED) == 0;
            item.state = (node.flags & SSW_MENU_FLAG_CHECKED) ? NSControlStateValueOn : NSControlStateValueOff;
            return item;
        }
    }
}

/* Same shape (depth and kind of every row): update titles, tags, and flags in place, which is
 * safe while the menu is tracking. */
- (void)updateMenu:(NSMenu *)menu from:(NSArray<SswMenuNode *> *)nodes {
    for (NSUInteger i = 0; i < nodes.count && i < (NSUInteger)menu.numberOfItems; i++) {
        SswMenuNode *node = nodes[i];
        NSMenuItem *item = [menu itemAtIndex:(NSInteger)i];
        if (node.kind == 's') continue;
        if (![item.title isEqualToString:node.title]) item.title = node.title;
        if (node.kind == 'h') continue;
        bool enabled = (node.flags & SSW_MENU_FLAG_DISABLED) == 0;
        if (item.enabled != enabled) item.enabled = enabled;
        if (node.kind == 'm') {
            item.submenu.title = node.title;
            [self updateMenu:item.submenu from:node.children];
            continue;
        }
        item.tag = (NSInteger)node.tag;
        NSControlStateValue st = (node.flags & SSW_MENU_FLAG_CHECKED) ? NSControlStateValueOn : NSControlStateValueOff;
        if (item.state != st) item.state = st;
    }
}

- (void)rebuildMenu:(NSArray<SswMenuNode *> *)nodes shape:(NSString *)shape {
    [self.menu removeAllItems];
    for (SswMenuNode *node in nodes) [self.menu addItem:[self makeItem:node]];
    self.menuShape = shape;
}

/* Rebuilding the item list while the menu tracks is the crash-prone case, so a change of
 * shape while open is deferred until the menu has closed and its action has been sent. */
- (void)setMenuNodes:(NSMutableArray<SswMenuNode *> *)nodes shape:(NSString *)shape {
    if ([shape isEqualToString:self.menuShape]) {
        [self updateMenu:self.menu from:nodes];
        self.pendingMenu = nil;
        self.pendingShape = nil;
        return;
    }
    if (self.menuOpen) {
        self.pendingMenu = nodes;
        self.pendingShape = shape;
        return;
    }
    self.pendingMenu = nil;
    self.pendingShape = nil;
    [self rebuildMenu:nodes shape:shape];
}

- (void)applyPendingMenu {
    self.applyScheduled = false;
    if (self.menuOpen || !self.pendingMenu) return;
    NSMutableArray *nodes = self.pendingMenu;
    NSString *shape = self.pendingShape;
    self.pendingMenu = nil;
    self.pendingShape = nil;
    [self rebuildMenu:nodes shape:shape];
}

- (void)menuWillOpen:(NSMenu *)menu {
    if (menu != self.menu) return;
    self.menuOpen = true;
    queue_push(SSW_EVENT_MENU_OPENED, 0);
}

- (void)menuDidClose:(NSMenu *)menu {
    if (menu != self.menu) return;
    self.menuOpen = false;
    queue_push(SSW_EVENT_MENU_CLOSED, 0);
    if (self.pendingMenu && !self.applyScheduled) {
        /* Default mode only: runs after tracking unwinds and the clicked item's action fired. */
        self.applyScheduled = true;
        [self performSelector:@selector(applyPendingMenu) withObject:nil afterDelay:0
                      inModes:@[ NSDefaultRunLoopMode ]];
    }
}

@end

/* ---------- C ABI ----------------------------------------------------------------------- */

static SswTray *g_tray;

int32_t ssw_tray_open(void) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    @autoreleasepool {
        if (g_tray) return g_pipe_read;
        [NSApplication sharedApplication];
        if (!pipe_open()) return SSW_ERR_FAILED;
        queue_reset();
        SswTray *tray = [SswTray new];
        if (![tray install]) {
            [tray uninstall];
            pipe_close();
            return SSW_ERR_FAILED;
        }
        g_tray = tray;
        return g_pipe_read;
    }
}

void ssw_tray_close(void) {
    if (![NSThread isMainThread]) return;
    @autoreleasepool {
        if (!g_tray) return;
        [g_tray uninstall];
        g_tray = nil;
        pipe_close();
        queue_reset();
    }
}

int32_t ssw_tray_set_visual(uint32_t visual, uint32_t spinning) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    if (visual > SSW_VISUAL_BROKEN || spinning > 1u) return SSW_ERR_INVALID;
    @autoreleasepool {
        if (!g_tray) return SSW_ERR_NOT_OPEN;
        [g_tray setVisual:visual spinning:spinning != 0];
        return SSW_OK;
    }
}

int32_t ssw_tray_set_tooltip(const uint8_t *text, size_t len) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    if (len > SSW_MAX_TOOLTIP_BYTES || (len > 0 && !text)) return SSW_ERR_INVALID;
    @autoreleasepool {
        if (!g_tray) return SSW_ERR_NOT_OPEN;
        NSString *tip = nil;
        if (len > 0) {
            tip = [[NSString alloc] initWithBytes:text length:len encoding:NSUTF8StringEncoding];
            if (!tip) return SSW_ERR_INVALID;
        }
        g_tray.item.button.toolTip = tip;
        return SSW_OK;
    }
}

int32_t ssw_tray_set_menu(const uint8_t *model, size_t len) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    if (len > SSW_MAX_MODEL_BYTES || (len > 0 && !model)) return SSW_ERR_INVALID;
    @autoreleasepool {
        if (!g_tray) return SSW_ERR_NOT_OPEN;
        NSMutableString *shape = [NSMutableString string];
        NSMutableArray<SswMenuNode *> *nodes = parse_menu_model(model, len, shape);
        if (!nodes) return SSW_ERR_INVALID;
        [g_tray setMenuNodes:nodes shape:shape];
        return SSW_OK;
    }
}

int32_t ssw_tray_next_event(uint32_t *kind, uint32_t *tag) {
    if (![NSThread isMainThread]) return SSW_ERR_NOT_MAIN;
    if (!kind || !tag) return SSW_ERR_INVALID;
    *kind = 0;
    *tag = 0;
    if (g_queue_len == 0) {
        pipe_drain();
        return 0;
    }
    SswEvent ev = g_queue[g_queue_head];
    g_queue_head = (g_queue_head + 1u) % SSW_EVENT_QUEUE_CAP;
    g_queue_len--;
    *kind = ev.kind;
    *tag = ev.tag;
    return 1;
}

uint64_t ssw_tray_dropped_events(void) {
    if (![NSThread isMainThread]) return 0;
    return g_dropped;
}
/* Lets the app-menu target wake the same loop: a click posts SSW_EVENT_APP_MENU with the
 * menu command id in `tag`, through the existing FIFO and self-pipe. */
void ssw_tray_post_event(uint32_t kind, uint32_t tag) {
    if (![NSThread isMainThread]) return;
    if (!g_tray) return;
    queue_push(kind, tag);
}
