# 纯产品默认界面与按需 Toolkit

SD-TOOLKIT-01 · PLAN-045 · 2026-12-19

## Default product surface

Opening a workspace renders only the product. There is no persistent project title, theme label, state dump, toolbar, AI bar, empty inspector or reserved editor gutter. The launcher remains a separate entry surface. Product operations, including form input and game actions, keep their normal behavior. Play never displays authoring tools.

## Contextual editing

- Select passive content or a 2D/3D object directly. For a working control, use Alt+click, a stationary secondary click, or choose Edit before clicking. A right drag in the 3D viewport still navigates. See [component selection](component-picking-and-input.md).
- On a selection, show the target outline and a compact tool strip near its visible bounds. Offer content or properties for App nodes, transform and animation for sprites, transform and level tools for 3D. Read-only selections remain inspectable. Open the inspector or AI composer only after an explicit action. AI changes remain scoped to the selected source and require acceptance.
- Clicking empty space or pressing Escape dismisses transient tools. A target outside the visible clip cannot keep an orphaned toolbar. Opening tools must leave product layout unchanged. Pending work must never be silently committed.

## Project commands

Right-click empty space, press F10, or use Ctrl+K to access Home, Create, Edit, Play, undo/redo, the workbench, AI, specialized editors, export and settings. F5 toggles Play and F3 controls diagnostics. Non-component operations such as reset confirmation may temporarily need a prompt. No selection is fabricated for these operations.

## Typed edits

Transform reads the selected attribute type. It accepts finite pairs for 2D positions and triples for 3D positions. Strings are decoded for editing and escaped once on submission. Invalid input stays in the editor with an inline message. Apply, undo and redo must keep the source, canvas position and next pick in sync.
