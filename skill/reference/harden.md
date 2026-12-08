Designs that only work with perfect data are not production-ready. Harden the interface against extreme inputs, errors, languages, and real-world network conditions.

## Assess Hardening Needs

Audit for:
1. **Extreme inputs**: very long text (100+ chars), empty/single-char text, special chars (emoji, RTL, accents, CJK), huge numbers (millions/billions), large lists (1,000+ items, 50+ options), and empty data.
2. **Error scenarios**: offline/slow/timed-out networks, API errors (400/401/403/404/429/500), validation/permission failures, rate limits, and concurrent double-submissions.
3. **Internationalization**: 30-40% longer translations (e.g., German), RTL (Arabic, Hebrew), CJK/emoji/multi-script UTF-8, and locale-specific dates, numbers, and currencies.

## Hardening Dimensions

### Text Overflow & Wrapping
- Handle long strings deliberately with ellipsis truncation, multi-line clamping, or `overflow-wrap: break-word` + `hyphens: auto`.
- Prevent flex/grid blowout with `min-width: 0` (and `min-height: 0` on grid items) plus `overflow: hidden` where appropriate.
- Size fluidly with `clamp()` and keep at least 16px body/input text on mobile (14px only for genuinely secondary text; iOS Safari force-zooms focused inputs under 16px, breaking form layouts). Verify layouts expand cleanly at 200% text zoom.

### Internationalization (i18n)
- **Text expansion**: leave 30-40% headroom in flexible containers; never put fixed widths (`w-24`) on buttons or text containers.
- **RTL support**: use CSS logical properties (`margin-inline-start`, `padding-inline`, `border-inline-end`) instead of physical left/right, and flip directional icons with `[dir="rtl"]` when needed.
- **Arabic-script specifics** (Arabic, Persian, Urdu, Pashto, Kurdish):
  - Preserve Zero-Width Non-Joiner (U+200C); never strip or normalize it away (Persian and Kurdish compound words depend on it).
  - Handle Yeh/Kaf variants: store original form (`ی` U+06CC / `ک` U+06A9 in Persian vs `ي` U+064A / `ك` U+0643 in Arabic) while matching both as equivalent in search and validation.
  - Format locale-aware digits (`Intl.NumberFormat('fa-IR')` / `'ar-SA'`) and calendars (Solar Hijri via `Intl.DateTimeFormat('fa-IR')`, Islamic via `'ar-SA-u-ca-islamic'`) instead of hardcoding Western numerals or Gregorian dates.
- **Locale formatting & pluralization**: use UTF-8 everywhere, format dates/numbers/currencies with `Intl.DateTimeFormat` and `Intl.NumberFormat`, and delegate plural rules to a real i18n library instead of English `count !== 1 ? 's' : ''`.

### Error Handling
- **Network & API errors**: explain what happened clearly with a retry action (and offline handling where applicable); map status codes cleanly (400 validation, 401 login redirect, 403 permission error, 404 not found, 429 rate limit, 500 generic error + support path) without crashing the entire screen.
- **Form validation**: place specific, corrective errors inline near fields, preserve user input on error, and avoid blocking valid submission.
- **Graceful degradation**: keep core flows resilient without JS where feasible, keep alt text on images, and provide fallbacks for unsupported CSS/JS features via feature detection (never browser sniffing).

### Edge Cases & Boundary Conditions
- **Empty & loading states**: cover empty lists, zero search results, empty notifications, and missing data with a clear next action; show scoped loading labels and estimates for long waits.
- **Large datasets**: paginate or virtualize (never render 10,000 items at once) and provide search/filter.
- **Concurrent operations**: disable/guard submit controls while in flight to prevent double-submission, handle race conditions, roll back failed optimistic updates, and surface conflicts.
- **Interrupted gestures** (custom sliders, drag surfaces, scrollable control strips):
  - If a second finger or pointer lands mid-drag, keep the original pointer or end cleanly; never jump to the new pointer.
  - When the browser cancels to scroll (`pointercancel`), loses capture (`lostpointercapture`), releases outside the control, or blurs the window (`blur`) mid-drag, clear the dragging state and release capture.
  - After every interruption, the next tap or drag works without a reload.
- **Permission states**: distinguish view-denied, edit-denied, and read-only modes with a clear reason.

### Input Validation, Accessibility & Performance Resilience
- **Validation**: pair client-side constraints (`maxlength`, `pattern`, `required`, `aria-describedby` hints) with mandatory server-side validation, sanitization, injection protection, and rate limiting.
- **Accessibility**: keep full keyboard navigation, logical tab order, modal focus management, skip links, ARIA live regions for dynamic changes, semantic HTML, and Windows High Contrast support (never color-only cues).
- **Performance & leaks**: use skeletons, progressive images, and service workers on slow connections; clean up listeners, subscriptions, timers, and abort in-flight requests on unmount; debounce rapid input and throttle scroll/resize handlers.

## Verify Hardening

Pair manual checks with unit, integration, E2E, visual, accessibility (axe/WAVE), and behavioral gesture regression tests (when the test runner can drive input):
- **Long text / Emoji / RTL / CJK**: 100+ char names, emoji in every input, Arabic/Hebrew, CJK.
- **Network & errors**: offline, throttled 3G, forced 4xx/5xx API errors, empty datasets, 1,000+ item lists.
- **Concurrent actions**: click submit 10 times rapidly.
- **Interrupted gestures**: add a second finger mid-drag, scroll across the control, release outside it, switch windows mid-drag, then drag again. State what produced the evidence (emulated viewport, synthesized touch, which engine, physical device) and name what stayed untested.

Avoid assuming perfect English input, fixed text widths, generic "Error occurred" banners, client-only validation, or letting one component failure block the whole interface.

When edge cases are covered, hand off to `{{command_prefix}}impeccable polish` for the final pass.
