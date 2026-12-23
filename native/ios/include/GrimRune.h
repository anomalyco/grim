#ifndef GRIM_RUNE_H
#define GRIM_RUNE_H

#ifdef __cplusplus
extern "C" {
#endif

// Grim's app factory exported by libgrimoire.a (Rust `grim_ios_create_view`).
// Returns a +1 retained RuneView* (UIView*); call on the UIKit main thread.
void *grim_ios_create_view(void);

#ifdef __cplusplus
}
#endif

#endif
