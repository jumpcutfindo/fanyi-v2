# Design system

Fanyi's visual language is a quiet, precise desktop tool: cool ink neutrals,
one confident blue, compact controls, and neutral workspaces so screenshots
and translations stay the focus.

## Token layers

Raw colours live only in
[`src/renderer/styles/tokens.css`](../src/renderer/styles/tokens.css). The
rest of the renderer consumes semantic tokens through Tailwind utilities
exposed by `@theme inline` in
[`src/renderer/index.css`](../src/renderer/index.css).

- **Primitives** are the shared `--brand-*` and `--neutral-*` ramps. The brand
  ramp is anchored on the blue in the Fanyi icon (`#2d41f0`); the neutral ramp
  carries a low-chroma ink tint so light and dark feel like one product.
- **Semantic tokens** name intent, not appearance. Every semantic token is
  defined in both `:root` and `.dark`; dark mode does not redefine shared
  primitives. Components use the semantic names, never ramp steps.
- **Surface roles** are `background`, `card`, `popover`, `muted`, `sidebar`,
  and their paired foreground tokens. Use them to express chrome, panels,
  workspace canvas, and floating surfaces instead of falling back to fixed
  colours.
- In light mode, chrome, cards, controls, and the dictionaries header share
  `background`/`card`; working areas use the darker `muted` surface, and
  `popover` is reserved for elevated floating layers. Reading panes such as the
  translation results use the base surface so their cards and controls stay on
  the same light field; canvas-like working areas (the preview workspace and
  dictionary results) stay on `muted`. New areas should follow that split
  instead of adding another background tone.

### Semantic colour roles

- `primary` is the brand action colour: primary buttons, checked controls,
  links, and focus emphasis. Dark mode uses a lighter brand tone with a dark
  foreground; do not reuse the light-mode fill on dark surfaces.
- `accent` is a subtle neutral interaction surface for hover and menu focus.
  It must not carry the saturated brand colour.
- `selected`, `selected-foreground`, and `selected-border` describe active
  navigation, selected rows/cards, active tabs, and word highlights.
- `destructive`, `success`, `warning`, and `info` describe state. They are not
  action-category colours; use button hierarchy for actions.
- `overlay` backs modal dialogs. Image backdrops and window chrome reuse
  existing foreground or destructive tokens because they do not need dedicated
  roles yet.

## Component conventions

- Build from the primitives in `src/renderer/components/ui` and express
  variants there. Feature components pass `variant`/`size` and layout classes
  instead of recolouring a primitive with one-off classes.
- Give every interactive element a visible `focus-visible` ring using `ring`,
  and use `input`, `border`, and `destructive` for invalid states. Do not rely
  on colour alone to communicate selection or status.
- Use the selected tokens for active state. Inactive tabs and rows use
  `muted-foreground`; avoid dimming whole controls with opacity unless they are
  disabled.
- Tooltips use the inverted foreground/background pair; status dots use status
  tokens; OCR health must stay separate from brand emphasis. Slider tracks use
  `input` so they remain visible on base and working surfaces alike.
- The document theme is the `.dark` class on the root element. Toasts receive
  the same resolved theme rather than reading the operating system separately.
- A platform or third-party exception may use a raw value only when no
  semantic token fits. Mark the line with `design-tokens-allow` and a nearby
  explanation; do not use the marker to avoid adding a needed token.

## Changing the system

1. Change shared ramps or semantic values in `styles/tokens.css`, and update
   both themes for any semantic addition.
2. Expose new semantic colours as utilities in `index.css`. Tokens consumed
   directly by base styles are the rare exception.
3. Run `pnpm design:check` (also part of `pnpm check`). It rejects raw palette
   utilities and colour literals outside the token file, missing dark-mode
   definitions, and unmapped tokens.
4. Review both themes, keyboard focus, and contrast before calling the change
   done. Normal text and meaningful UI boundaries need at least 4.5:1 and 3:1
   contrast respectively; decorative hover tints are exempt.
