# Design system

Fanyi's visual language is a quiet, precise desktop tool: warm paper neutrals
in light mode, neutral dark surfaces, one confident blue, compact controls,
and restrained workspaces so screenshots and translations stay the focus.

## Token layers

Raw colours live only in
[`src/renderer/styles/tokens.css`](../src/renderer/styles/tokens.css). The
rest of the renderer consumes semantic tokens through Tailwind utilities
exposed by `@theme inline` in
[`src/renderer/index.css`](../src/renderer/index.css).

- **Primitives** are the shared `--brand-*` ramp anchored on the blue in the
  Fanyi icon (`#2d41f0`), plus the radius. Brand primary, selection, focus, and
  highlight roles stay on that ramp in both themes.
- **Borrowed surfaces and status roles** follow OpenChamber's
  `openchamber-light` theme for the warm paper light surfaces and
  OpenCode's `opencode-dark` theme for the dark surfaces. The dark surface
  values carry a very slight brand-hue shift and stronger borders than the
  source theme so panels stay distinct. Interaction tints, statuses, and
  elevated surfaces come from those themes too; only the brand-driven roles
  use Fanyi colours.
- **Semantic tokens** name intent, not appearance. Every semantic token is
  defined in both `:root` and `.dark`; dark mode does not redefine shared
  primitives. Components use the semantic names, never ramp steps.
- **Surface roles** are `background`, `card`, `popover`, `muted`, `sidebar`,
  `preview`, `image-backdrop`, and their paired foreground tokens. Use them to
  express chrome, panels, workspace canvas, the preview canvas, image mats, and
  floating surfaces instead of falling back to fixed colours. `preview` matches
  `muted` in light mode and steps darker in dark mode so the screenshot area
  recedes. `image-backdrop` is the neutral matte behind screenshot images: grey
  in light mode and the active-tab/card surface in dark mode. Do not recreate
  image mats with foreground opacity utilities.
- In light mode, chrome, cards, controls, and the dictionaries header share
  `background`/`card`; working areas use the darker `muted` surface, and
  `popover` is reserved for elevated floating layers. Reading panes such as the
  translation results use the base surface so their cards and controls stay on
  the same light field; canvas-like working areas (the preview workspace and
  dictionary results) use `preview` or `muted`. New areas should follow that
  split instead of adding another background tone.

### Semantic colour roles

- `primary` is the brand action colour: primary buttons, checked controls,
  links, and focus emphasis. Dark mode uses a lighter brand tone with a dark
  foreground; do not reuse the light-mode fill on dark surfaces.
- `accent` and `secondary` are translucent neutral interaction tints for
  hover, menu focus, and quiet controls. They must not carry the saturated
  brand colour.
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
