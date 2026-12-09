Performance is a feature. Measure first to identify the actual bottleneck for this interface, fix it, then verify the before/after numbers. Do not optimize what is not slow.

## Assess Performance

Measure before changing code: Core Web Vitals (**LCP**, **INP**, **CLS**), load timing (FCP, TTI, TBT), JS/CSS/image payload sizes, runtime frame rate/CPU/memory, and network waterfall/request counts. Isolate what is slow (initial load, interaction, or animation), what causes it, and who feels it (especially mobile and slow connections).

## Optimization Strategy

### Loading Performance
- **Images**: serve WebP/AVIF, resize to display dimensions (never ship 3,000px for a 300px slot), lazy-load below-fold images only (never lazy-load LCP/above-fold media), use responsive `srcset`/`sizes` and `<picture>`, compress at ~80-85% quality, and serve via CDN.
- **JavaScript & CSS**: route- and component-level code splitting, tree shaking, drop unused dependencies and dead CSS, inline critical CSS and defer the rest, minify, and use CSS containment for independent regions.
- **Fonts**: use `font-display: swap` or `optional`, subset character ranges (`unicode-range`), preload critical WOFF2 faces, limit loaded weights, or use system fonts where appropriate.
- **Loading strategy**: prioritize critical resources (`async`/`defer` non-critical scripts), preload key assets, prefetch likely next routes, cache with service workers, and leverage HTTP/2 or HTTP/3.

### Rendering & Animation Performance
- **Prevent layout thrashing**: batch all DOM layout reads (`offsetHeight`, `getBoundingClientRect`) before DOM style writes rather than alternating reads and writes inside loops.
- **DOM & lists**: keep DOM shallow and small, apply `contain` and `content-visibility: auto` to long off-screen sections, and virtualize very long lists (`react-window`, TanStack Virtual).
- **Paint & compositing**: prefer `transform` and `opacity` for movement while allowing bounded blur, filters, masks, clip paths, shadows, and color shifts when they deliver real polish; avoid casual animation of layout properties (`width`, `height`, `top`, `left`, margins); use `will-change` only as a targeted hint for known heavy animations (never globally); keep expensive paint regions small and isolated.
- **60fps interaction**: budget <= 16ms per frame, drive JS animations with `requestAnimationFrame`, avoid long JS tasks during motion, debounce/throttle scroll handlers, and use `IntersectionObserver` for viewport detection.

### Framework & Network Optimization
- **Framework**: memoize genuinely expensive components/computations (`memo`, `useMemo`, `useCallback`), avoid unnecessary re-renders and hot inline allocations, profile with framework DevTools before micro-optimizing.
- **Network**: strip unused third-party scripts, inline tiny critical assets, paginate large API responses, request only needed fields, enable gzip/brotli and HTTP caching headers, serve static assets from CDN, and adapt payload weight on slow connections (`navigator.connection`) with optimistic updates and progressive enhancement.

## Core Web Vitals Targets

- **LCP < 2.5s**: optimize and preload hero media, inline critical CSS, use SSR and CDN.
- **INP < 200ms** (replaced FID in March 2024): break up long tasks, defer non-critical JS, move heavy work to web workers, cut script execution time.
- **CLS < 0.1**: set explicit dimensions or `aspect-ratio` on media/embeds/ads, never inject content above existing content, avoid layout-shifting animations.

## Verify Improvements

Compare before/after numbers using Chrome DevTools (Lighthouse, Performance panel), WebPageTest, CrUX/RUM, and bundle analyzers across low-end Android devices and throttled 3G networks, not just desktop Chrome on fast Wi-Fi. Confirm zero functional or accessibility regressions and verify the UI genuinely feels faster.

Avoid optimizing without measuring, trading away accessibility, breaking features, carpeting `will-change`, lazy-loading above-fold content, or chasing micro-optimizations ahead of the real bottleneck.

When the user-facing numbers move, hand off to `{{command_prefix}}impeccable polish` for the final pass.
