#ifndef AIUSAGE_FFI_H
#define AIUSAGE_FFI_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define AIUSAGE_ABI_VERSION 1
#define AIUSAGE_DONUT_SIZE 32
#define AIUSAGE_DONUT_BYTES (AIUSAGE_DONUT_SIZE * AIUSAGE_DONUT_SIZE * 4)

#define AIUSAGE_CAUSE_SLEEP 0
#define AIUSAGE_CAUSE_LOCK 1
#define AIUSAGE_CAUSE_DISPLAY 2

typedef struct AiusageHub AiusageHub;

/* Runs on a Rust worker thread, or on the calling thread inside
   aiusage_hub_patch_config. event_json is valid only during the call.
   Never call aiusage_hub_destroy from inside the callback. */
typedef void (*AiusageCallback)(void *userdata, const char *event_json);

uint32_t aiusage_abi_version(void);

/* Returns NULL on failure. No callback runs after aiusage_hub_destroy returns. */
AiusageHub *aiusage_hub_create(const char *fixture_path, AiusageCallback callback, void *userdata);
void aiusage_hub_destroy(AiusageHub *hub);

/* Returned strings are owned by the caller and must be released with aiusage_string_free. */
char *aiusage_hub_state_json(const AiusageHub *hub);
char *aiusage_hub_patch_config(const AiusageHub *hub, const char *patch_json);
char *aiusage_hub_summary(const AiusageHub *hub, const char *provider, const char *lang);
char *aiusage_hub_login(const AiusageHub *hub, const char *provider);

void aiusage_hub_remember_position(const AiusageHub *hub, const char *monitor_key, double right, double top);
void aiusage_hub_reset_position(const AiusageHub *hub, const char *monitor_key);
void aiusage_hub_set_pill(const AiusageHub *hub, bool pill);
void aiusage_hub_refresh(const AiusageHub *hub);
void aiusage_hub_retry(const AiusageHub *hub, const char *provider);
void aiusage_hub_set_power(const AiusageHub *hub, uint8_t cause, bool on);

bool aiusage_render_donut(double percent_or_negative, uint8_t *out_rgba, size_t out_len);
void aiusage_string_free(char *s);

#ifdef __cplusplus
}
#endif

#endif
