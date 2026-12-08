# Melo typefaces

Melo's interface is set in **Anthropic Serif** (UI and body copy) with
**Anthropic Mono** for numbers, durations and keyboard shortcuts.

These fonts are © Anthropic PBC and are **not redistributable**. They are
never committed to this repository; each machine supplies its own copy.

## Option A — fonts installed on the system (no files needed)

If the fonts are already installed for your user (e.g. Windows
`%LOCALAPPDATA%\Microsoft\Windows\Fonts\AnthropicSerif-Regular.ttf`), Melo
picks them up through `local()` in `src/fonts.css`:

| Face        | Installed full name                |
|-------------|------------------------------------|
| Serif       | `Anthropic Serif Web Text Light`   |
| Mono        | `Anthropic Mono Web`               |

Both are variable fonts (Serif: `wght` 300–800, `opsz` 16–48; Mono: `wght`
300–800). The name table calls the Serif "Light" because 300 is the default
instance; Melo declares the full `font-weight: 300 800` range and renders at
400 / 600.

## Option B — bundle them into your local build

Copy the files into `public/fonts/local/` (git-ignored):

```
public/fonts/local/AnthropicSerif-Regular.ttf
public/fonts/local/AnthropicMono-Regular.ttf
```

`AnthropicSerif-Bold.ttf` from the same package is the same variable font
and is not needed.

## Fallbacks

When neither is present the app still renders correctly:

- Latin: Georgia → system serif (Mono: SF Mono / Cascadia Mono / Consolas).
- Chinese (the Anthropic fonts have no CJK glyphs, so this is always used for
  Chinese text): PingFang SC → Microsoft YaHei UI → Microsoft YaHei →
  Noto Sans CJK SC.
