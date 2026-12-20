# Canvas boxes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Hollow boxes and coloured, see-through text boxes on the existing canvas, on the Mac and the web.

**Architecture:** Two small additions to the canvas data in `crates/project` (a colour on every item, a new
`Content::Outline` kind), then the app draws them with the item code that already exists in
`crates/app/src/canvas_items.rs`. Colours reuse the highlighter's colour row and `set_color`, which
are already on screen in canvas mode.

**Tech Stack:** Rust 2024, gpui (pinned Zed commit), serde / serde_json. No new crates.

**Spec:** `docs/superpowers/specs/2026-12-20-canvas-boxes-design.md`

## Global Constraints

- Branch `try/boxes` off `try/sync`; merge only when `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass, and after a real browser check (`arxiv -o`).
- Commits: `crate: verb thing`, ≤ 50 chars, tests in the same commit, **no attribution lines** (no Co-Authored-By).
- Keep to the spec: about one short test per behaviour, no extra features.
- Copy: sentence case, no full stops on labels; never colour alone to carry meaning.
- Before each coding step invoke `ponytail` and `better-code`; after code changes run `graphify update .`.
- Log decisions in `decisions.md` (what, alternatives, why, how to undo).

## Review Focus

1. **Arrow ends inside a hollow box.** Dragging an arrow end onto a note that sits inside a newer hollow box must bind to the note, not the box (`Board::item_in` returns the newest item touching the pointer). Test: Task 1 `an_outline_is_touched_only_near_its_border`, used by Task 2.
2. **Old projects.** A saved item with no `color` field must still load (items use `deny_unknown_fields`, so a *missing* field is fine only with `#[serde(default)]`). Test: Task 1 `an_item_saved_without_a_colour_is_yellow`.
3. **A hollow box over the paper.** Selecting paper text inside a hollow box must still work: the box's interior gets no mouse handlers. Test: Task 2 `a_click_inside_a_box_reaches_what_is_under_it`.
4. **A highlight selected while recolouring.** `set_color` must recolour the annotation *or* the canvas item, not both (selecting one clears the other today: `select_object` sets `self.selected = None`). Test: Task 3 `a_swatch_recolours_the_selected_box`.
5. **Tiny hollow box.** Below `3 * HANDLE` there's no resize handle (existing rule); the four border strips must still be grabbable to move it. Covered by the border-strip approach in Task 2; no extra test.

---

### Task 1: Item colours and the hollow box kind (data)

**Files:**
- Modify: `crates/project/src/canvas.rs` (Item, Content, new `Item::touches`)
- Modify: `crates/project/src/doc.rs:450` (test `sticky()` literal gets `color`)
- Modify: `crates/store/src/projects.rs:471` (test literal), `crates/store/src/context.rs:89` (notes.md skips outlines)
- Modify: `crates/app/src/canvas_items.rs:59, 110, 511` (`text_of`, `add_item` literal, `framed` match), so the workspace builds
- Test: `crates/project/src/canvas.rs` (new `#[cfg(test)] mod tests`), `crates/store/src/projects.rs` tests

**Interfaces:**
- Produces:
  - `Item { id: u64, bounds: Rect, content: Content, #[serde(default)] pub color: document::Color }`, with `color` last.
  - `Content::Outline`: a unit variant, the hollow box (no text).
  - `impl Item { pub fn touches(&self, near: Rect) -> bool }`: `true` for every kind but `Outline`; for `Outline`, `false` only when `near` lies strictly inside `bounds` (all four of `near`'s edges inside).

- [ ] **Step 1: Write the failing tests**

In `crates/store/src/projects.rs` tests:
```rust
#[test]
fn an_item_saved_without_a_colour_is_yellow() {
    let json = r#"{"id":1,"bounds":{"x":0.0,"y":0.0,"width":10.0,"height":10.0},"content":{"Sticky":"Why?"}}"#;
    let item: Item = serde_json::from_str(json).unwrap();
    assert_eq!(item.color, Color::Yellow);
    let outline = Item { content: Content::Outline, color: Color::Blue, ..item };
    let json = serde_json::to_string(&outline).unwrap();
    assert_eq!(serde_json::from_str::<Item>(&json).unwrap(), outline);
}
```
(Match the JSON to `Rect`'s real serde shape if it differs; the point is: no `color` key.)

In `crates/project/src/canvas.rs`:
```rust
#[test]
fn an_outline_is_touched_only_near_its_border() {
    let bounds = Rect { x: 0., y: 0., width: 100., height: 100. };
    let near = |x, y| Rect { x, y, width: 10., height: 10. };
    let outline = Item { id: 1, bounds, content: Content::Outline, color: Color::Yellow };
    assert!(!outline.touches(near(45., 45.)));   // in the middle
    assert!(outline.touches(near(-5., 45.)));    // across the left edge
    let sticky = Item { content: Content::Sticky(String::new()), ..outline.clone() };
    assert!(sticky.touches(near(45., 45.)));
}
```

- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p store an_item_saved_without -- --nocapture; cargo test -p project an_outline_is_touched`
Expected: compile errors (`no field color`, `no variant Outline`).

- [ ] **Step 3: Implement**

Add the field and variant above. Fix every `Item { .. }` literal with `color: Color::default()` (or the test's own). `text_of` → `Content::Outline => None`; `framed` → `Content::Outline => place` for now; `context.rs` → `Content::Outline => None` (a hollow box has no text for notes.md).

- [ ] **Step 4: Run the tests**

Run: `cargo test -p project -p store && cargo build -p app`
Expected: PASS, app builds.

- [ ] **Step 5: Commit**

```bash
git commit -am "project: add item colours and hollow boxes"
```

---

### Task 2: The hollow box tool and its border-only hit

**Files:**
- Modify: `crates/app/src/canvas_items.rs` (`Tool::Outline`, `place_item`, `draw_item`, `framed`, `canvas_tools`)
- Modify: `crates/app/src/canvas_view.rs:274` (`item_in` takes a filter), `:779` (`Tool::Outline` places like stickies)
- Modify: `crates/app/src/canvas_arrows.rs:180` (`end_for` passes the filter)
- Modify: `crates/app/src/paper_view.rs:682, 768, 2060` (action `OutlineTool`, key `b`)
- Test: `crates/app/src/canvas_items.rs` tests

**Interfaces:**
- Consumes: `Content::Outline`, `Item::touches` (Task 1).
- Produces:
  - `Tool::Outline`; toolbar button label **"Box"** (debug selector `"Box"`), placed after "Sticky note".
  - `Board::item_in(&self, rect: Rect, keep: impl Fn(u64) -> bool) -> Option<u64>`: the newest item in `rect` for which `keep` is true.
  - Debug selectors `"edge-top-{id}"`, `"edge-right-{id}"`, `"edge-bottom-{id}"`, `"edge-left-{id}"` on the border strips.

Behaviour:
- A click with the tool places a **240 × 160** box at the pointer (same as stickies: click to place, then resize with the corner). No text editor opens (`edit_text` already returns when `text_of` is `None`).
- Drawn as a 2 px border (screen px, not scaled) in `color_hsla(item.color)`, no fill, `rounded(4 * zoom)`; selected or snapped → `theme.accent` border as today.
- The outer element has **no** mouse handlers and no `block_mouse_except_scroll`. Four absolute strips, `EDGE = 6.` px thick, inside the bounds along each side, each with `block_mouse_except_scroll`, `cursor_move` and the same `press(false)` listener. The resize handle stays as is.
- `aria_label("Box")`, `role(Role::Group)`.
- `end_for` keeps an item only if `item.touches(near)`, so an arrow end in a box's middle snaps to what's under it.

- [ ] **Step 1: Write the failing test**

```rust
#[gpui::test]
fn a_click_inside_a_box_reaches_what_is_under_it(cx: &mut TestAppContext) {
    let (view, cx) = open_canvas(cx);
    let at = view.read_with(cx, |v, _| v.board.center());
    let rect = |w, h| Rect { x: at.x, y: at.y, width: w, height: h };
    let (note, outline) = view.update(cx, |v, cx| {
        let note = v.add_item(Content::Sticky("In".into()), rect(60., 40.), cx);
        let outline = v.add_item(Content::Outline, Rect { x: at.x - 50., y: at.y - 50., ..rect(200., 200.) }, cx);
        (note, outline)
    });
    frame(cx);
    click(format!("item-{note}").leak(), cx);
    assert_eq!(view.read_with(cx, |v, _| v.board.selected), Some(Object::Item(note)));
    click(format!("edge-top-{outline}").leak(), cx);
    assert_eq!(view.read_with(cx, |v, _| v.board.selected), Some(Object::Item(outline)));
}
```
And in the same test, after `cx.simulate_keystrokes("b")` and a click on empty canvas, assert the last item's content is `Content::Outline` with width 240.

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p app a_click_inside_a_box`
Expected: FAIL (no `edge-top-*` element; `b` does nothing).

- [ ] **Step 3: Implement** as described under Behaviour.

- [ ] **Step 4: Run the app tests**

Run: `cargo test -p app`
Expected: PASS, including the existing arrow-snap tests.

- [ ] **Step 5: Commit**

```bash
git commit -am "app: draw hollow boxes on the canvas"
```

---

### Task 3: Colour boxes with the highlighter row, real transparency

**Files:**
- Modify: `crates/app/src/paper_view.rs:1366` (`set_color`), `:1616` (swatches get names)
- Modify: `crates/app/src/canvas_items.rs` (`add_item` uses `self.color`; `framed` takes `&Item`)
- Modify: `decisions.md` (new entry, see Step 6)
- Test: `crates/app/src/canvas_items.rs` tests

**Interfaces:**
- Consumes: `Item.color` (Task 1), `PaperView.color` and `set_color` (existing: last chosen highlighter colour).
- Produces: `fn framed(item: &Item, place: Div, selected: bool, zoom: f32, theme: Theme) -> Div`.

Behaviour:
- `set_color(color)`: sets `self.color`; recolours the selected annotation as today, **else** the selected canvas item (`board.selected == Some(Object::Item(id))`) through `doc.edit_item(id, |item| item.color = color)`: one undoable command. The ⌃⌘1–5 shortcuts come free.
- `add_item` sets `color: self.color`, so new boxes take the colour last chosen.
- Sticky (text box) fill: `color_hsla(item.color).opacity(0.35)` drawn with real alpha (replace the `theme.background.blend(..)`); text stays `theme.text`. Text and image items ignore `color`.
- Each existing swatch gets `.role(Role::Button)`, `.aria_label("Yellow" | "Green" | "Blue" | "Pink" | "Purple")` and `.aria_selected(self.color == color)`, so colour isn't the only cue.

- [ ] **Step 1: Write the failing test**

```rust
#[gpui::test]
fn a_swatch_recolours_the_selected_box(cx: &mut TestAppContext) {
    let (view, cx) = open_canvas(cx);
    let at = view.read_with(cx, |v, _| v.board.center());
    let id = view.update(cx, |v, cx| {
        v.add_item(Content::Outline, Rect { x: at.x, y: at.y, width: 100., height: 100. }, cx)
    });
    frame(cx);
    click("color-2", cx); // Blue
    let color = |cx: &mut VisualTestContext| view.read_with(cx, |v, cx| v.doc.read(cx).item(id).unwrap().color);
    assert_eq!(color(cx), Color::Blue);
    cx.simulate_keystrokes("cmd-z");
    assert_eq!(color(cx), Color::Yellow);
    let next = view.update(cx, |v, cx| v.add_item(Content::Outline, Rect { x: at.x, y: at.y, width: 50., height: 50. }, cx));
    assert_eq!(view.read_with(cx, |v, cx| v.doc.read(cx).item(next).unwrap().color), Color::Blue);
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p app a_swatch_recolours`
Expected: FAIL (colour stays Yellow).

- [ ] **Step 3: Implement** as described under Behaviour.

- [ ] **Step 4: Run all checks**

Run: `cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test`
Expected: all pass.

- [ ] **Step 5: Real check on both targets**

Run `arxiv -o -d` and `arxiv -o`; on a paper, Tab to the canvas, press B, click, colour it blue, put a sticky over the paper and confirm the text under it reads; reopen the project and confirm the colours stayed. Read `graphify-out/logs/*.log` if anything fails.

- [ ] **Step 6: Log decisions and commit**

Add a `decisions.md` entry "B1–B4, canvas boxes (2026-12-20)": only the outline moves (alt: carry contents; undo: move items inside on drag); the sticky note is the text box (alt: a third kind); click places a 240 × 160 box, like stickies (alt: drag to draw, as the design first said); a hollow box is hit only on its border (alt: whole area). Then:

```bash
git commit -am "app: colour boxes, see-through text boxes"
graphify update .
```
