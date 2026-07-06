---
name: Stellar Source Verifier
colors:
  surface: '#10131a'
  surface-dim: '#10131a'
  surface-bright: '#363940'
  surface-container-lowest: '#0b0e14'
  surface-container-low: '#191c22'
  surface-container: '#1d2026'
  surface-container-high: '#272a31'
  surface-container-highest: '#32353c'
  on-surface: '#e1e2eb'
  on-surface-variant: '#c9c4d8'
  inverse-surface: '#e1e2eb'
  inverse-on-surface: '#2e3037'
  outline: '#928ea1'
  outline-variant: '#484555'
  surface-tint: '#c9bfff'
  primary: '#c9bfff'
  on-primary: '#2e009c'
  primary-container: '#917eff'
  on-primary-container: '#28008a'
  inverse-primary: '#5d3fe0'
  secondary: '#a6e6ff'
  on-secondary: '#003543'
  secondary-container: '#14d1ff'
  on-secondary-container: '#00566b'
  tertiary: '#bcc7de'
  on-tertiary: '#263143'
  tertiary-container: '#8691a7'
  on-tertiary-container: '#1f2a3c'
  error: '#ffb4ab'
  on-error: '#690005'
  error-container: '#93000a'
  on-error-container: '#ffdad6'
  primary-fixed: '#e5deff'
  primary-fixed-dim: '#c9bfff'
  on-primary-fixed: '#1a0063'
  on-primary-fixed-variant: '#441cc8'
  secondary-fixed: '#b7eaff'
  secondary-fixed-dim: '#4cd6ff'
  on-secondary-fixed: '#001f28'
  on-secondary-fixed-variant: '#004e60'
  tertiary-fixed: '#d8e3fb'
  tertiary-fixed-dim: '#bcc7de'
  on-tertiary-fixed: '#111c2d'
  on-tertiary-fixed-variant: '#3c475a'
  background: '#10131a'
  on-background: '#e1e2eb'
  surface-variant: '#32353c'
typography:
  display-lg:
    fontFamily: Inter
    fontSize: 48px
    fontWeight: '700'
    lineHeight: 56px
    letterSpacing: -0.02em
  headline-lg:
    fontFamily: Inter
    fontSize: 32px
    fontWeight: '600'
    lineHeight: 40px
    letterSpacing: -0.01em
  headline-lg-mobile:
    fontFamily: Inter
    fontSize: 24px
    fontWeight: '600'
    lineHeight: 32px
  headline-md:
    fontFamily: Inter
    fontSize: 24px
    fontWeight: '600'
    lineHeight: 32px
  body-lg:
    fontFamily: Inter
    fontSize: 18px
    fontWeight: '400'
    lineHeight: 28px
  body-md:
    fontFamily: Inter
    fontSize: 16px
    fontWeight: '400'
    lineHeight: 24px
  code-md:
    fontFamily: JetBrains Mono
    fontSize: 14px
    fontWeight: '400'
    lineHeight: 20px
  code-sm:
    fontFamily: JetBrains Mono
    fontSize: 12px
    fontWeight: '400'
    lineHeight: 18px
  label-caps:
    fontFamily: Inter
    fontSize: 12px
    fontWeight: '700'
    lineHeight: 16px
    letterSpacing: 0.05em
rounded:
  sm: 0.25rem
  DEFAULT: 0.5rem
  md: 0.75rem
  lg: 1rem
  xl: 1.5rem
  full: 9999px
spacing:
  unit: 4px
  container-padding: 24px
  gutter: 16px
  stack-sm: 8px
  stack-md: 16px
  stack-lg: 32px
---

## Brand & Style
The design system is engineered for precision, clarity, and trust within the Soroban ecosystem. It targets developers who require a high-signal environment for smart contract verification. 

The aesthetic is **Modern Corporate with a Technical Edge**, leaning into the dark mode defaults of IDEs and developer consoles. It prioritizes information density and logical hierarchy over decorative elements. By utilizing a "Dark Space" aesthetic—composed of deep navies and vibrant, purposeful neon accents—the UI evokes the feeling of a high-performance command center. The style avoids "Web3 fluff" (like heavy glassmorphism or distracting gradients) in favor of crisp borders, structural clarity, and a focus on code legibility.

## Colors
The palette is built on a foundation of deep dark navy to minimize eye strain during long development sessions. 

- **Primary & Secondary:** These are reserved for high-priority actions and brand-specific highlights. Use the Purple-to-Blue gradient only for primary CTAs or verification "Success" states to reinforce the Stellar brand identity.
- **Surface Tones:** Use `#13171F` for container backgrounds to create a subtle lift from the `#0B0E14` base.
- **Status Colors:** These are non-negotiable semantic markers. Use them for build logs, validation badges, and error messaging. Ensure they maintain a 4.5:1 contrast ratio against the dark background.

## Typography
The system employs a dual-font strategy:
- **Inter** handles all UI scaffolding, navigation, and instructional text. It is chosen for its exceptional legibility at small sizes and its professional, neutral character.
- **JetBrains Mono** is used for all technical data, including contract addresses, WASM hashes, Rust code snippets, and terminal outputs.

**Hierarchy Rules:**
- Use `label-caps` (all caps) for section headers in sidebars or small metadata labels.
- Code blocks should always use `code-md` or `code-sm` to ensure alignment and character distinction (e.g., distinguishing `0` from `O`).

## Layout & Spacing
The layout follows a **12-column fixed grid** on desktop (max-width: 1280px) to maintain focus and prevent text lines from becoming too long. On tablet and mobile, the layout shifts to a fluid 4-column structure.

**Spacing Rhythm:**
- A base unit of **4px** is used for all measurements.
- Vertical rhythm should primarily use **16px** (stack-md) for separating component groups and **32px** (stack-lg) for major sections.
- For sidebars (e.g., file explorers or verification history), use a compact **8px** gutter to maximize the viewable area for technical data.

## Elevation & Depth
Depth is achieved through **Tonal Layering** combined with subtle outlines rather than heavy shadows.

1.  **Level 0 (Base):** `#0B0E14` - The main application canvas.
2.  **Level 1 (Card/Surface):** `#13171F` - Used for primary content containers. These should have a 1px border of `#1E293B`.
3.  **Level 2 (Popovers/Modals):** `#1E293B` - Used for elements that temporarily overlay the UI. These feature a "Deep Shadow": `0px 12px 32px rgba(0, 0, 0, 0.5)`.

**Interaction Depth:** 
Buttons and interactive cards should use a subtle inner glow or a primary-colored border-bottom (2px) on hover to indicate focus without shifting the layout.

## Shapes
The shape language balances technical rigidity with modern approachability. 

- **Standard Cards:** Use a **12px** (rounded-lg) radius.
- **Input Fields/Buttons:** Use an **8px** (default) radius.
- **Badges/Chips:** Use **full-round (pill)** shapes for status indicators (e.g., "Verified", "Pending") to distinguish them from interactive buttons.
- **Code Blocks:** Use a **4px** radius to maintain a more "structured" and blocky feel, consistent with terminal aesthetics.

## Components
- **Buttons:** 
    - *Primary:* Gradient background (Purple to Blue), white text, bold weight.
    - *Secondary:* Ghost style with `#1E293B` border and white text.
- **Input Fields:** Dark background (`#0B0E14`), `#1E293B` border. On focus, the border transitions to the primary Blue (`#00D1FF`) with a subtle outer glow.
- **Verification Cards:** Should feature a left-accent border (4px width) colored by status (Success, Error, etc.).
- **Code Editor / Viewer:** Integrated syntax highlighting using a "One Dark" or similar theme that complements the navy background. Include line numbers and a "Copy" utility button in the top right.
- **Status Badges:** Small, uppercase text with a low-opacity background tint of the status color (e.g., Success Green at 10% opacity) and a solid 1px border.
- **Progress Stepper:** A vertical stepper for the multi-stage verification process (Fetch, Build, Compare, Verify), using the Blue accent for the active state and Green for completed steps.
