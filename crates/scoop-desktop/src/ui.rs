//! Shared typography, colors and controls. All icons are embedded, including
//! the brand icons used by rows that come from an untrusted package source.
use crate::scale::TextScale;
pub(crate) use crate::scale::text_px;
use gpui::{prelude::*, *};
use gpui_component::{scroll::ScrollableElement as _, tooltip::Tooltip};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "assets"]
struct Files;

pub struct Assets;
impl AssetSource for Assets {
    fn load(&self, path: &str) -> anyhow::Result<Option<Cow<'static, [u8]>>> {
        if let Some(file) = Files::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit_assets::AllAssets.load(path)
    }
    fn list(&self, path: &str) -> anyhow::Result<Vec<SharedString>> {
        let mut items = gpui_kit_assets::AllAssets.list(path)?;
        items.extend(
            Files::iter()
                .filter(|s| s.starts_with(path))
                .map(|p| SharedString::from(p.into_owned())),
        );
        Ok(items)
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub scale: TextScale,
    pub dark: bool,
    pub base: Hsla,
    pub canvas: Hsla,
    pub inset: Hsla,
    pub hover: Hsla,
    pub pressed: Hsla,
    pub selected: Hsla,
    pub text: Hsla,
    pub secondary: Hsla,
    pub muted: Hsla,
    pub border: Hsla,
    pub divider: Hsla,
    pub accent: Hsla,
    pub link: Hsla,
    pub success: Hsla,
    pub danger: Hsla,
    pub warning: Hsla,
    pub on_accent: Hsla,
}
impl Palette {
    pub fn new(scale: TextScale, dark: bool) -> Self {
        let c = |day, night| -> Hsla { rgb(if dark { night } else { day }).into() };
        Self {
            scale,
            dark,
            base: c(0xf3f6fa, 0x1c2024),
            canvas: c(0xffffff, 0x24282d),
            inset: c(0xf7f9fc, 0x292e34),
            hover: c(0xeff3f8, 0x30363e),
            pressed: c(0xe3e9f1, 0x39414b),
            selected: c(0xe5f1fc, 0x203e56),
            text: c(0x19202b, 0xf0f3f7),
            secondary: c(0x485870, 0xc0ccda),
            muted: c(0x62748c, 0x9baabd),
            border: c(0xdce3eb, 0x3d454f),
            divider: c(0xe9edf3, 0x333942),
            accent: c(0x0067b9, 0x62bcf9),
            link: c(0x0063ad, 0x80caff),
            success: c(0x137744, 0x69d69c),
            warning: c(0x995900, 0xf6c578),
            danger: c(0xbc2832, 0xff8993),
            on_accent: c(0xffffff, 0x102232),
        }
    }
}

/// When a dialog changes its font or expands commands, the previous hints
/// would leave its scrollbar using the old content height until every row
/// has been visited. Reset the hints without jumping back to the first row.
pub fn reflow_rows(state: &ListState, estimate: Pixels) {
    let end = state.is_scrolled_to_end() == Some(true);
    let anchor = state.logical_scroll_top();
    state.reset_with_uniform_height(state.item_count(), estimate);
    if end {
        state.scroll_to_end();
    } else {
        state.scroll_to(anchor);
    }
}

/// GPUI 0.3 clears all offscreen heights on first layout and when the list
/// width changes. Restore estimates after prepaint so End and the scrollbar
/// can reach rows that haven't been drawn yet. Retain the exact heights of
/// measured rows, including shorter section headings and wrapped warnings.
pub fn virtual_rows(
    state: &ListState,
    estimate: Pixels,
    render_item: impl FnMut(usize, &mut Window, &mut App) -> AnyElement + 'static,
) -> Div {
    let before = state.viewport_bounds().size;
    let at_end = state.is_scrolled_to_end() == Some(true);
    let measured = state.clone();
    div()
        .relative()
        .child(list(state.clone(), render_item).size_full())
        .on_children_prepainted(move |_, window, _| {
            let after = measured.viewport_bounds().size;
            if before.width != after.width {
                measured.clone().with_uniform_item_height(estimate);
            }
            if before != after && at_end {
                measured.scroll_to_end();
                window.request_animation_frame();
            }
        })
        .vertical_scrollbar(state)
}

/// Center empty states when there is room. In short windows let users scroll
/// all the way to their actions without cutting off the first line.
pub fn empty_panel(id: &'static str, content: Div) -> Div {
    div().flex_1().min_h_0().min_w_0().child(
        col()
            .size_full()
            .child(content.flex_none().min_h_full().w_full())
            .overflow_y_scrollbar()
            .id(id),
    )
}

pub fn row() -> Div {
    div().flex().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}
pub fn icon(name: &'static str, size: f32, color: Hsla) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(px(size))
        .flex_shrink_0()
        .text_color(color)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Primary,
    Quiet,
    Danger,
    Selected,
}
pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    kind: Kind,
    p: Palette,
) -> Stateful<Div> {
    let label = label.into();
    let (fg, bg, hover, stroke) = match kind {
        Kind::Normal => (p.text, p.canvas, p.hover, p.border),
        Kind::Quiet => (
            p.secondary,
            transparent_black(),
            p.hover,
            transparent_black(),
        ),
        Kind::Primary => (p.on_accent, p.accent, p.accent.opacity(0.88), p.accent),
        Kind::Selected => (p.link, p.selected, p.selected, p.link.opacity(0.35)),
        Kind::Danger => (
            p.danger,
            p.danger.opacity(0.06),
            p.danger.opacity(0.13),
            p.danger.opacity(0.28),
        ),
    };
    row()
        .id(id)
        .role(Role::Button)
        .aria_label(label.clone())
        .tab_index(0)
        .justify_center()
        .flex_shrink_0()
        .h(p.scale.control(32.))
        .px(px(12.))
        .gap(px(6.))
        .rounded(px(6.))
        .border_1()
        .border_color(stroke)
        .bg(bg)
        .text_color(fg)
        .text_size(text_px(13.))
        .whitespace_nowrap()
        .font_weight(FontWeight::MEDIUM)
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .focus_visible(move |s| s.border_color(p.link))
        .active(|s| s.opacity(0.75))
        .when(!label.is_empty(), |this| this.child(label))
}
pub fn tool(id: impl Into<ElementId>, name: &'static str, p: Palette) -> Stateful<Div> {
    button(id, "", Kind::Quiet, p)
        .size(px(30.))
        .px_0()
        .child(icon(name, 17., p.secondary))
}
pub fn labelled(button: Stateful<Div>, name: impl Into<SharedString>) -> Stateful<Div> {
    let label = name.into();
    button
        .aria_label(label.clone())
        .tooltip(move |window, cx| Tooltip::new(label.clone()).build(window, cx))
}
pub fn toolbar(p: Palette) -> Div {
    row()
        .flex_shrink_0()
        .min_h(p.scale.control(60.))
        .py(px(8.))
        .flex_wrap()
        .px(px(18.))
        .gap(px(8.))
        .border_b_1()
        .border_color(p.divider)
}
pub fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(text_px(19.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .child(text.into())
}
pub fn spacer() -> Div {
    div().flex_1().min_w_0()
}
pub fn dot(color: Hsla) -> Div {
    div().size(px(6.)).rounded_full().flex_shrink_0().bg(color)
}
pub fn caption(t: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(text_px(12.))
        .text_color(p.muted)
        .truncate()
        .child(t.into())
}

pub fn package_icon(id: &str, name: &str, size: f32) -> AnyElement {
    let token = id.to_ascii_lowercase();
    let base = if token.starts_with("python.python.") {
        "python"
    } else if token.contains("openjs.nodejs") {
        "nodejs"
    } else if token.contains("burntsushi.ripgrep") {
        "ripgrep"
    } else if token.starts_with("github.cli") {
        "github"
    } else if token.contains('/') || !token.contains('.') {
        name
    } else {
        token.rsplit('.').next().unwrap_or(name)
    };
    let mut key = base.to_ascii_lowercase();
    for suffix in ["-nightly", "-portable", "-beta", "-bin", "-insiders"] {
        if let Some(stem) = key.strip_suffix(suffix) {
            key = stem.to_string();
            break;
        }
    }
    let brand = match key.as_str() {
        "git" | "git-lfs" => "git-icon",
        "gh" | "github" | "githubdesktop" => "github-icon",
        "nodejs" | "nodejs-lts" => "nodejs-icon",
        "vscode" | "visualstudiocode" => "visual-studio-code",
        "googlechrome" => "chrome",
        "docker" | "dockerdesktop" => "docker-icon",
        "ffmpeg" => "ffmpeg-icon",
        "typescript" => "typescript-icon",
        "npm" => "npm-icon",
        "kotlin" => "kotlin-icon",
        "slack" => "slack-icon",
        "discord" => "discord-icon",
        "postman" => "postman-icon",
        "mysql" => "mysql-icon",
        "mongodb" => "mongodb-icon",
        "obsidian" => "obsidian-icon",
        "sublime-text" => "sublimetext-icon",
        "kubectl" => "kubernetes",
        "terraform" => "terraform-icon",
        "android-studio" => "android-icon",
        "rustup" => "rust",
        "windows-terminal" | "windowsterminal" => "terminal",
        "zoom" => "zoom-icon",
        "cloudflared" => "cloudflare-icon",
        "spotify" => "spotify-icon",
        "vivaldi" => "vivaldi-icon",
        "powertoys" => "microsoft-windows-icon",
        "edge" => "microsoft-edge",
        "ubuntults" => "ubuntu",
        k if k.starts_with("temurin") || k.starts_with("openjdk") || k.starts_with("oraclejdk") => {
            "java"
        }
        k if k.starts_with("python") && k[6..].chars().all(|c| c.is_ascii_digit()) => "python",
        k => k,
    };
    let asset = format!("brands/{brand}.svg");
    if brand
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
        && Files::get(&asset).is_some()
    {
        return img(asset)
            .size(px(size))
            .flex_shrink_0()
            .object_fit(ObjectFit::Contain)
            .into_any_element();
    }
    let fills = [
        0x2a84b2, 0x16786a, 0x8568cc, 0x916129, 0x5471cc, 0xbb4982, 0x587485, 0xaa5422,
    ];
    let hash = key
        .bytes()
        .fold(0usize, |a, c| a.wrapping_mul(31).wrapping_add(c as usize));
    let (glyph, fill) = match key.as_str() {
        "7zip" => ("file-archive", 0x525d6d),
        "aria2" => ("cloud-download", 0x009d8c),
        "fzf" => ("search", 0x8845bb),
        "fastfetch" => ("monitor", 0x208cda),
        "jq" => ("file-braces", 0xb16c0a),
        "sudo" => ("terminal", 0x363b43),
        "pwsh" | "powershell" => ("terminal", 0x117fd2),
        "ripgrep" => ("search", 0xbd521e),
        "wget" => ("cloud-download", 0x0091cf),
        "curl" => ("globe", 0x197498),
        "zig" => ("triangle", 0xcd8111),
        "bat" => ("file-terminal", 0x506dce),
        "cmake" => ("triangle", 0x0598c3),
        "vlc" => ("triangle", 0xed8404),
        "vim" => ("code-xml", 0x18814b),
        _ => ("box", fills[hash % fills.len()]),
    };
    row()
        .justify_center()
        .flex_shrink_0()
        .size(px(size))
        .rounded(px(size * 0.23))
        .bg(rgb(fill))
        .child(icon(glyph, size * 0.75, white()))
        .into_any_element()
}

/// Keep screen-reader identifiers in release builds. During a native walkthrough,
/// record the rendered bounds so input targets work across DPI and font sizes.
pub trait ControlId: Sized {
    fn control_id(self, id: impl Into<SharedString>) -> Self;
}
impl ControlId for Stateful<Div> {
    fn control_id(self, id: impl Into<SharedString>) -> Self {
        let id = id.into();
        let item = self.accessibility_id(id.clone());
        #[cfg(feature = "ui-test")]
        let item = item.child(
            canvas(
                move |bounds, _, _| crate::walkthrough::record(id, bounds),
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        );
        item
    }
}
