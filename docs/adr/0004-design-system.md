# ADR 0004: Swiss-precision design system

## Status
Accepted

## Context
The first UI used default rounded cards, soft blues and icon-badge empty states. It read as generic.

## Decision
- **Type.** Inter Tight for text and headings, Geist Mono for numbers and counters. Large, tightly tracked headings. Labels are 13px weight 500 in sentence case.
- **Color.** The interface is 90–95% neutral, on warm paper (`#f7f6f3`) and warm near-black ink (`#141413`). It never uses pure black or white. There is one accent, International Orange (`#ee4b00`, or `#ff5c1a` in dark mode), and it is used only for small marks: the active nav bar, tab underline, focus ring and links.
- **Shape.** Corners are 3 to 6px, borders are 1px hairlines at 12% ink, and headers are opaque with no blur.
- **Motion.** Buttons lift 1px on hover and press 1px down, with 90–150ms transitions on `cubic-bezier(.2,.8,.2,1)`. There is no overshoot and no fade-in on scroll.
- **Copy.** Plain sentences. Empty states are typographic, with no icon badges.

All tokens are CSS variables in `web/src/styles/index.css` and are exposed to Tailwind through `@theme inline`. The light and dark themes swap only the variables.
