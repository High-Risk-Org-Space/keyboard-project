#ifndef KB_IME_H
#define KB_IME_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#if defined(_WIN32) || defined(__CYGWIN__)
  #ifdef KB_FFI_EXPORTS
    #define KB_API __declspec(dllexport)
  #else
    #define KB_API
  #endif
#else
  #define KB_API __attribute__((visibility("default")))
#endif

/**
 * Opaque handle to a kb-core IME engine instance.
 * Not thread-safe for concurrent mutation; serialize calls per instance.
 */
typedef struct KbEngine KbEngine;

typedef enum KbInputMode {
    KB_MODE_ZH = 0,
    KB_MODE_EN = 1,
} KbInputMode;

typedef enum KbCandidateKind {
    KB_CAND_ZH = 0,
    KB_CAND_EN = 1,
    KB_CAND_EMOJI = 2,
    KB_CAND_PUNCT = 3,
    KB_CAND_RAW = 4,
    KB_CAND_SNIPPET = 5,
} KbCandidateKind;

typedef enum KbKeyModifier {
    KB_MOD_NONE  = 0,
    KB_MOD_SHIFT = 1u << 0,
    KB_MOD_CTRL  = 1u << 1,
    KB_MOD_ALT   = 1u << 2,
    KB_MOD_META  = 1u << 3,
} KbKeyModifier;

/**
 * Special key codes for KbKeyEvent.key_code when not a printable Unicode scalar.
 * Printable ASCII/Unicode keys may set key_code = 0 and codepoint = scalar,
 * or set key_code to the ASCII value.
 */
typedef enum KbKeyCode {
    KB_KEY_NONE      = 0,
    KB_KEY_BACKSPACE = 0x08,
    KB_KEY_TAB       = 0x09,
    KB_KEY_ENTER     = 0x0D,
    KB_KEY_SHIFT     = 0x10,
    KB_KEY_ESCAPE    = 0x1B,
    KB_KEY_SPACE     = 0x20,
    KB_KEY_PAGE_UP   = 0x21,
    KB_KEY_PAGE_DOWN = 0x22,
    KB_KEY_LEFT      = 0x25,
    KB_KEY_UP        = 0x26,
    KB_KEY_RIGHT     = 0x27,
    KB_KEY_DOWN      = 0x28,
    KB_KEY_DELETE    = 0x2E,
} KbKeyCode;

typedef struct KbFuzzyConfig {
    bool zh_z;
    bool ch_c;
    bool sh_s;
    bool n_l;
    bool f_h;
    bool in_ing;
    bool en_eng;
    bool an_ang;
    bool r_l;
    /** Appended later; occupies former tail padding, so KbEngineConfig layout is unchanged. Zero-initialize the struct. */
    bool ian_iang;
    bool uan_uang;
} KbFuzzyConfig;

typedef struct KbEngineConfig {
    /** Path to a compiled KBDT dictionary (.bin). NULL or empty means an empty lexicon (there is no built-in dictionary). */
    const char* dict_path;
    /** Path to the on-device user-learning file, stored encrypted (XChaCha20-Poly1305). Pass "user_learning.kbl"; a legacy plain-text "*.db" path is still accepted and migrated to "user_learning.kbl" in the same directory. NULL or empty disables persistence. */
    const char* user_db_path;
    KbFuzzyConfig fuzzy;
    size_t max_candidates;
    /** If true, kb_engine_new installs the on-device heuristic reranker (kb-rerank). Default (kb_engine_default_config): false. */
    bool enable_rerank;
    bool enable_learning;
    /** Appended: path for encrypted explicit snippets. NULL/empty = in memory only. */
    const char* snippet_path;
    /** Appended: path for encrypted local daily aggregate counters. NULL/empty = in memory only. */
    const char* stats_path;
    /** Appended: record local daily aggregate counters (no text, no cloud). Default true. */
    bool enable_stats;
} KbEngineConfig;

typedef struct KbKeyEvent {
    /** KbKeyCode value (or 0 for pure Unicode codepoint). */
    uint32_t key_code;
    /** Unicode scalar value (e.g. 'a', '1', ','), or 0 for non-printable keys. */
    uint32_t codepoint;
    /** Bitmask of KbKeyModifier. */
    uint32_t modifiers;
    /** true on key-down, false on key-up (Shift toggle typically uses key-up/down). */
    bool is_press;
} KbKeyEvent;

typedef struct KbCandidate {
    const char* text;
    const char* reading;
    const char* comment;
    float score;
    uint8_t kind;
    /* Bytes of decoder input covered; < full composition for prefix
       candidates (partial selection keeps remainder composing). */
    uint32_t consumed;
} KbCandidate;

typedef struct KbEngineOutput {
    bool consumed;
    const char* commit_text;
    const char* preedit_text;
    uint32_t preedit_cursor;
    const KbCandidate* candidates;
    size_t candidate_count;
    size_t highlighted_index;
    KbInputMode mode;
} KbEngineOutput;

typedef struct KbEmojiEntry {
    const char* glyph;
    const char* name;
    const char* category;
} KbEmojiEntry;

typedef struct KbEmojiList {
    const KbEmojiEntry* items;
    size_t count;
} KbEmojiList;

typedef struct KbSnippet {
    uint64_t id;
    /** Typed trigger, or NULL. */
    const char* trigger;
    const char* label;
    const char* text;
    bool pinned;
} KbSnippet;

typedef struct KbSnippetList {
    const KbSnippet* items;
    size_t count;
} KbSnippetList;

/** Returns a default KbEngineConfig (pointers are NULL; caller may override). */
KB_API KbEngineConfig kb_engine_default_config(void);

/** Creates a new engine instance. Returns NULL on error. */
KB_API KbEngine* kb_engine_new(const KbEngineConfig* config);

/** Frees an engine instance. Safe to call with NULL. */
KB_API void kb_engine_free(KbEngine* engine);

/** Returns the current input mode (ZH or EN). */
KB_API KbInputMode kb_engine_get_mode(const KbEngine* engine);

/** Sets the current input mode (ZH or EN). */
KB_API void kb_engine_set_mode(KbEngine* engine, KbInputMode mode);

/** Toggles between ZH and EN modes and returns the new mode. */
KB_API KbInputMode kb_engine_toggle_mode(KbEngine* engine);

/** Marks the active input field as sensitive (password); clears composition/context, disables learning, snippet surfacing and stats. */
KB_API void kb_engine_set_sensitive(KbEngine* engine, bool sensitive);

/** Clears current composition/preedit state without committing. */
KB_API void kb_engine_reset(KbEngine* engine);

/** Processes a key event. Caller must free returned output with kb_engine_output_free(). */
KB_API KbEngineOutput* kb_engine_process_key(KbEngine* engine, const KbKeyEvent* event);

/** Selects candidate at 0-based index. Caller must free returned output with kb_engine_output_free(). */
KB_API KbEngineOutput* kb_engine_select_candidate(KbEngine* engine, size_t index);

/** Selects candidate by global 0-based index (output carries the full list). Free with kb_engine_output_free(). */
KB_API KbEngineOutput* kb_engine_select_candidate_global(KbEngine* engine, size_t index);

/** Commits current raw ASCII buffer. Caller must free returned output with kb_engine_output_free(). */
KB_API KbEngineOutput* kb_engine_commit_raw(KbEngine* engine);

/** Frees a KbEngineOutput returned by the engine. Safe to call with NULL. */
KB_API void kb_engine_output_free(KbEngineOutput* output);

/** Queries emoji/symbol/kaomoji catalog. query and category may be NULL. Free with kb_emoji_list_free(). */
KB_API KbEmojiList* kb_engine_get_emoji(const KbEngine* engine, const char* query, const char* category);

/** Frees a KbEmojiList. Safe to call with NULL. */
KB_API void kb_emoji_list_free(KbEmojiList* list);

/** Adds an explicit snippet/custom phrase; returns its id, 0 on refusal (including scrub-flagged content). trigger may be NULL. Clipboard content is never recorded. */
KB_API uint64_t kb_engine_snippet_add(KbEngine* engine, const char* trigger, const char* label, const char* text);

/** Lists up to `limit` explicit snippets (0 = all). Free with kb_snippet_list_free(). */
KB_API KbSnippetList* kb_engine_snippet_list(const KbEngine* engine, size_t limit);

/** Removes a snippet by id. */
KB_API bool kb_engine_snippet_remove(KbEngine* engine, uint64_t id);

/** Frees a KbSnippetList. Safe to call with NULL. */
KB_API void kb_snippet_list_free(KbSnippetList* list);

/** Injects the host's current local day number for daily aggregate counters. */
KB_API void kb_engine_set_current_day(KbEngine* engine, int64_t day);

/** JSON array of local daily aggregate counters (no text). Free with kb_string_free(). */
KB_API char* kb_engine_stats_snapshot_json(const KbEngine* engine);

/** JSON object of aggregated today/last-7/last-30/retained counters (no text), for stats screens. Free with kb_string_free(). */
KB_API char* kb_engine_stats_summary_json(const KbEngine* engine);

/**
 * Incident-inbox bundle JSON for a user-initiated report. The host owns
 * endpoint/route/client key (entered by the user after install, never
 * baked into builds) and performs the HTTPS POST with the x-client-key
 * header. client_key/endpoint/route are redacted verbatim from the
 * bundle. Free with kb_string_free().
 */
KB_API char* kb_engine_user_report_json(const KbEngine* engine,
                                        const char* app,
                                        const char* app_version,
                                        const char* host_label,
                                        const char* timestamp,
                                        const char* platform,
                                        const char* note,
                                        bool include_stats,
                                        const char* client_key,
                                        const char* endpoint,
                                        const char* route);

/** Sensitive-content bitmask for text (0 = clean). See kb_core::scrub::SensitiveKinds. */
KB_API uint32_t kb_scrub_classify(const char* text);

/** Redacted copy of text. Free with kb_string_free(). */
KB_API char* kb_scrub_redact(const char* text);

/** Frees a string from kb_engine_stats_snapshot_json / kb_engine_stats_summary_json / kb_engine_user_report_json / kb_scrub_redact. Safe with NULL. */
KB_API void kb_string_free(char* s);

/** Flushes user-learning data to disk (if user_db_path was configured). */
KB_API bool kb_engine_save_user_data(const KbEngine* engine);

/** Returns static version string of kb-ffi. */
KB_API const char* kb_engine_version(void);

#ifdef __cplusplus
}
#endif

#endif /* KB_IME_H */
