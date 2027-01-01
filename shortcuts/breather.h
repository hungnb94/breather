// What the Rust side of the app offers to the Swift side. The other way there
// is only `breather_report_focus` in Bridge.swift.

#include <stddef.h>
#include <stdint.h>

/// `bytes` is only valid during the call.
typedef void (*breather_answered)(void *_Nullable context, const uint8_t *_Nonnull bytes, size_t length);

/// Call it on the main thread, with a request as JSON that is valid during the
/// call. `answered` is called exactly once, maybe later.
void breather_ask(const uint8_t *_Nullable request, size_t length, void *_Nullable context,
                  breather_answered _Nonnull answered);
