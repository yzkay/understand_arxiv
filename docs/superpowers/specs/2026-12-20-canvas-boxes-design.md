# Canvas boxes (hollow and text, coloured, see-through)

## Intent

The user wants to draw their own diagrams around a paper: boxes they place by hand, in colour,
see-through so what's underneath still shows. Two kinds: a **hollow box** (outline only) and a
**text box** (a box you type in). Nothing generated, no diagram language: just boxes.

## Goals

- Two box kinds on the existing canvas (Tab mode), on the Mac and the web.
- Each box has one of the five highlighter colours (yellow, green, blue, pink, purple).
- Boxes are see-through: the paper, notes and arrows under them stay visible.
- Boxes behave like today's canvas items: place with a tool, drag to move, drag a corner to resize,
  Delete removes, ⌘Z / ⌘⇧Z undo and redo, arrows bind to their sides, autosave keeps them.

## Non-goals

- No new canvas, no separate diagram layer. This adds to `crates/project/src/canvas.rs` and the
  existing canvas view.
- No grouping: moving a hollow box moves only its outline, not what's inside it.
- No other shapes (circles, diamonds), no custom colours, no border styles, no layout tools.

## Anti-goals

- A hollow box must never block clicks on what it surrounds.
- Old projects must open unchanged.

## Approaches

1. **Add two item kinds to the existing canvas** (chosen). Drawing, dragging, resizing, undo,
   arrows, saving, culling and the web build all come free.
2. Typst-rendered diagrams from text (the math crate already has Typst): neat output, but the user
   types a description instead of placing boxes. Not what was asked.
3. A separate diagram layer: re-implements drag, undo, arrows and saving for the same boxes.

The user confirmed approach 1 ("just add the features" to the canvas they read in).

## Design

- **Text box = the sticky note, now coloured.** The sticky tool keeps its place in the toolbar;
  its box gets a colour and real transparency (today it's an opaque blend over the background).
  No third text kind.
- **Hollow box:** a new tool in the canvas toolbar, shortcut **B**. A 2 px border in the chosen
  colour, no fill (or a very faint tint of it). Clickable only on its border, with the same 6 px
  hit tolerance as arrows; clicks inside reach whatever is under it.
- **Colour:** while a box is selected, a row of five swatches (the highlighter colours) sets it.
  New boxes take the colour last chosen. Colours come from the existing `color_hsla`, so they work
  in light and dark. Each swatch has a name (for screen readers and tooltips), so colour is never
  the only cue.
- **See-through:** text-box fill at roughly 35 % alpha of its colour, drawn with real alpha.
  Text stays fully opaque in the theme's text role.
- **Drawing order:** boxes follow the existing rule (newer on top). A hollow box has no fill, so
  order rarely matters.
- **Storage:** the colour is saved with the item; an item saved by an older version (no colour)
  reads as yellow, so old sticky notes look the same. The hollow box is a new `Content` variant.
  `notes.md` export: hollow boxes have no text and are skipped; text boxes export as stickies do now.

## Acceptance criteria

1. Given canvas mode, when the user presses B and clicks, a hollow box appears there (240 × 160, resized by its corner, like a sticky note).
2. Given a hollow box around a note, when the user clicks the note inside it, the note is selected,
   not the box.
3. Given a selected box, when the user picks "Blue", the box turns blue and stays blue after
   reopening the project.
4. Given a text box over the paper, the paper's text under it is still readable.
5. When the user draws an arrow to a box's side and moves the box, the arrow follows.
6. A project saved before this change opens with its sticky notes yellow, as before.

## Left to the builder

- Exact serde shape of the colour field and the new variant, as long as criterion 6 holds.
- Colours reuse the highlighter colour row, already on screen in canvas mode.
- Record the decisions (outline-only move, sticky becomes the text box, B shortcut, border-only
  hit) in `decisions.md`.
