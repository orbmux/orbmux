# Parallax before the first prompt

## Terminal preview

Run this sample in a UTF-8 terminal at least 70 columns wide. It shows the same 32 × 11 cell mark on dark and light backgrounds. Both use the 18% blend. The example uses flat ink to check the silhouette and sets its own backgrounds for comparison. Orbmux will keep the pane background.

```sh
while IFS='|' read -r row rest; do
  printf '\033[48;2;24;24;24m\033[38;2;60;60;60m %s \033[0m' "$row"
  printf '\033[48;2;224;224;224m\033[38;2;188;188;188m %s \033[0m\n' "$row"
done <<'PARALLAX'
                                |
           ⢀⣀⣤⣤⣴⣦⣤⣤⣀⡀           |
        ⢀⣠⣾⣿⣿⣿⡿⠿⠛⠛⠛⠉⠉⠁          |
       ⣠⣾⣿⡿⠛⠉⣀⣤⣴⣶⣾⣿⣿⣿⣿⣿⣿⣿⣿⠷⠖⠂   |
      ⢰⡿⠛⢁⣤⣶⣿⣿⠿⠛⠛⠉⠉⠉⠉⠉⠙⠛⠉ ⣀⣤⡶   |
      ⠋⣠⣴⣿⣿⠟⠉ ⣠⣶⣶⣄     ⢠⣾⣿⣿⠏    |
     ⢀⣼⣿⣿⠟⠁  ⢸⣿⣿⣿⣿⡇  ⢀⣴⣿⣿⡟⠁     |
    ⣰⣿⣿⡿⠃     ⠙⠿⠿⠋ ⣀⣴⣿⣿⠟⠋⣠      |
   ⠾⠛⠉ ⣀⣤⣄⣀⣀⣀⣀⣀⣤⣤⣶⣿⣿⠿⠛⢁⣤⣾⠇      |
   ⠠⠴⢶⣿⣿⣿⣿⣿⣿⣿⣿⡿⠿⠟⠛⠉⣀⣤⣾⣿⡿⠋       |
          ⢀⣀⣀⣤⣤⣤⣶⣾⣿⣿⣿⡿⠋⠁        |
           ⠈⠉⠛⠛⠻⠟⠛⠛⠉⠁           |
                                |
PARALLAX
```

The ring slopes up to the right. The central dot stays separate from the ring, and two narrow gaps separate the ring from the planet. Show the symbol alone. The prompt remains the strongest element in the pane.

## Context

The reference is the installed Codex CLI 0.177.1. Its [first-screen renderer](https://github.com/openai/codex/blob/68bee04c62461278e97c4b88a9b04770aaa8539b/codex-rs/tui/src/empty_state_animation.rs#L201-L297) paints a settled pose into a Ratatui buffer. Its [Rust rasterizer](https://github.com/openai/codex/blob/68bee04c62461278e97c4b88a9b04770aaa8539b/codex-rs/tui/src/empty_state_animation/renderer.rs) converts a [signed distance field](https://github.com/openai/codex/blob/68bee04c62461278e97c4b88a9b04770aaa8539b/codex-rs/tui/src/empty_state_animation/geometry.rs) into shaded dots, packs eight dots into a Braille character and averages their color. The [idle opacity](https://github.com/openai/codex/blob/68bee04c62461278e97c4b88a9b04770aaa8539b/codex-rs/tui/src/empty_state_animation/sequence.rs#L5-L6) is 0.18. [Visibility checks](https://github.com/openai/codex/blob/68bee04c62461278e97c4b88a9b04770aaa8539b/codex-rs/tui/src/app/empty_state_policy.rs) separate temporary views from real conversation content.

## Goals / Non-Goals

Use the same Braille rendering technique and initial contrast with the [approved Parallax artwork](../../../assets/logo.svg). After 10 uninterrupted seconds at an empty prompt, play the Orbit preview's entrance once and keep its planet and moon in motion. Orbmux owns terminal output through [Crossterm](../../../src/ui/terminal.rs). Feed the generated cells into its existing rows without mouse capture, a graphics protocol or a separate process.

## Decisions

### Reserve space after layout

Compute a rectangle of consecutive blank rows in the current pane. Keep headers, status, notices, input rules, hints, plugin status lines and split borders in their existing positions.

| Surface | Eligibility | Available rows |
| --- | --- | --- |
| [New thread](../../../src/ui/client.rs) | Ordinary `Screen::New`, no picker, empty draft | In `compose_frame`, between the end of the truncated heading and `start`, the first prompt row |
| [First prompt](../../../src/ui/thread.rs) | `view.first_prompt` and `Conversation::needs_first_prompt()`, plus the checks below | In `ThreadView::viewport`, after any status row and before `footer_row`, inside the gutters |

Use the full snapshot to veto archived threads, any entry, saved drafts, a goal, active turns, pending requests, results and activity. An absent local draft and an exactly empty draft both qualify. Read the [current draft](../../../src/ui/client.rs) without trimming or editing it. Suppress decoration while editing with Ctrl+G, choosing commands, displaying a panel, resolving a connection error or handling a submission. Recheck on return. A successful send or park ends eligibility immediately. A rejected edit leaves the original draft intact.

The client checks eligibility each time it builds a frame, including when a popup needs a background or a pane asks for close confirmation. In the reader, `ThreadView::viewport` records the unused row range after placing the status. `ThreadFrame::paint_padding` gives the renderer only those rows and applies the gutter to the result. The composer uses the same renderer before applying its inset. Neither path adds anything to `Entry`, `Transcript` or the wrapped history cache. Typing, undo, paste, refresh and screen changes remove the image through the normal row diff.

### Fit the local pane

Let W and H be the free width and height in cells after layout. Leave two columns on each side and one row above and below. Skip drawing when W < 30 or H < 11. Otherwise use integer arithmetic.

```text
rows = min(21, H - 2, floor((W - 4) × 21 / 60))
cols = ceil(rows × 60 / 21)
x    = floor((W - cols) / 2)
y    = floor((H - rows) / 2)
```

Offsets start at the free rectangle's top left. Codex caps its fresh-screen stage at 60 × 21 and hides it when space runs out. Orbmux also fits the available height to accommodate shorter splits. Recompute on resize, zoom, handoff and layout changes.

| Free cells | Stage | Offset |
| --- | --- | --- |
| 96 × 30 | 60 × 21 | 18, 4 |
| 76 × 13 | 32 × 11 | 22, 1 |
| 30 × 11 | 26 × 9 | 2, 1 |
| 29 × 11 or 30 × 10 | Hidden | — |

### Draw the mark

1. The [build script](../../../build/parallax.rs) converts the three paths in `assets/logo.svg` into a 289 × 225 signed distance field. It samples at half-unit intervals and applies the even-odd fill rule to each path separately. The [client renderer](../../../src/ui/parallax.rs) embeds the resulting 65,025 bytes and interpolates between samples. No checkout is needed at runtime. The small [text badge](../../../assets/logo.txt) is a separate asset. Stretching it would lose the ring gaps.
2. Fit the source rectangle from (8, 24) to (152, 136) uniformly around (80, 80). Use cell pixel dimensions from Crossterm's `window_size()` when valid, otherwise assume cells twice as tall as wide. Sample the center of each dot on a grid of `2 × cols` by `4 × rows`. The preview uses the fallback aspect ratio.
3. Keep the mark front-facing. Use the field gradient at the contour for a subtle bevel, with the pane foreground as the brightest ink. Average only occupied dots in each cell. Pack the four rows of left/right bits as `[1,8] [2,16] [4,32] [64,128]`. Emit `U+2800 + mask` for a nonzero mask and leave the other cells blank.
4. Follow Codex's [color blend](https://github.com/openai/codex/blob/68bee04c62461278e97c4b88a9b04770aaa8539b/codex-rs/tui/src/color.rs#L7-L12). For each 8-bit channel truncate `0.18 × ink + 0.82 × background`. Prefer the actual pane colors from tmux or known terminal defaults. The lifted prompt surface is a different background. In 256-color mode use the nearest fixed palette entry. If either color is unknown, the palette is limited to 16 colors or quantization loses the mark, use [dimmed default text](../../../src/ui/layout.rs). Suppress decoration for `NO_COLOR`, `TERM=dumb` or known incompatible glyph widths.
5. Apply foreground styling after cell layout and reset it before gaps and at line endings. Let `Terminal::draw` perform all output. Cache the static raster per pane by size, pixel aspect and palette.

### Animate Orbit

Start a monotonic 10-second wait when the focused pane first paints an eligible mark. Only a successful paint renews the deadline. Keyboard input, paste, a change of pane, a reported terminal focus loss or any frame without eligible padding cancels the current run. Other empty panes keep their static marks. Clearing a prompt or returning to a fresh thread starts the full wait again. A resize that leaves enough space preserves elapsed time.

The [Orbit renderer](../../../src/ui/parallax/orbit.rs) uses the same dot centers as the static image. During the first 1.7 seconds, two additional distance fields let the shell and belt retract independently. The dot lifts away as a moon, the planet grows and a tilted ring appears. Intersect each viewing ray with the two spheres and trace the ring only inside its narrow slab. Use the nearest surface for shading and visibility.

The moon accelerates into a five-second orbit. The ring rocks once per orbit. Light sweeps across the planet and back over two orbits, so position, velocity and lighting match at the loop boundary. The loop never replays the entrance or fades to the logo. Dark panes use coral and cream, light panes use darker shades. With unknown colors, keep the initial mark dim and use the dark Orbit palette on color-capable terminals. Limited terminals keep dim foreground styling.

Render at 16 frames per second. Shorten the existing input poll to the next frame deadline while leaving the regular data refresh schedule unchanged. Derive the frame index from elapsed time and skip missed frames. Cache rendered rows on demand for at most 27 entrance frames and 160 loop frames. Discard them on cancellation or a change in stage size, cell aspect or palette.

## Risks / Trade-offs

Fonts and terminals vary in dot shape and dim support. An unrecognized palette may yield a stronger mark. Verify the default fallback in a real tmux pane and keep the prompt readable. Terminal selection can capture visible glyphs, but the application must never insert them into editable text or history.

The build script reads the artwork's absolute `M`, `L`, `C` and `Z` commands. A new SVG export that uses other commands requires a matching change to the reader. The [standalone terminal test](../../../tests/terminal_switch.rs) compares every row of the 32 × 11 mark with the preview above.

## Verification

Use the [acceptance scenarios](specs/conversation-empty-state/spec.md) and [checklist](tasks.md). Compare otherwise identical frames with the mark enabled and hidden. Only the reserved cells may differ. Inspect a styled capture for color reset and an ordinary capture for shape, position and removal.
