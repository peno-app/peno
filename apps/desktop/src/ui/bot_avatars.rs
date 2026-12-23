//! Built-in default bot avatars: bunny, bear and frog.

use nsh_core::element::ImageSrc;
use nsh_core::prelude::*;

const BUNNY: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <rect width="64" height="64" rx="18" fill="#FFD9E8"/>
  <rect x="18" y="7" width="9" height="27" rx="4.5" fill="#FFFDFB" transform="rotate(-8 22.5 20)"/>
  <rect x="37" y="7" width="9" height="27" rx="4.5" fill="#FFFDFB" transform="rotate(8 41.5 20)"/>
  <circle cx="32" cy="39" r="16" fill="#FFFDFB"/>
  <circle cx="25.5" cy="37" r="2.4" fill="#3B2D27"/>
  <circle cx="38.5" cy="37" r="2.4" fill="#3B2D27"/>
  <ellipse cx="32" cy="41.5" rx="2" ry="1.4" fill="#F28AAE"/>
  <path d="M29 43.5q3 2.5 6 0" fill="none" stroke="#3B2D27" stroke-width="1.6" stroke-linecap="round"/>
</svg>"##;

const BEAR: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <rect width="64" height="64" rx="18" fill="#FFF3D2"/>
  <circle cx="19" cy="20" r="7" fill="#B9784A"/>
  <circle cx="45" cy="20" r="7" fill="#B9784A"/>
  <circle cx="32" cy="36" r="17" fill="#C68A5A"/>
  <ellipse cx="32" cy="42" rx="10" ry="8" fill="#F7D9B8"/>
  <circle cx="25" cy="33" r="2.4" fill="#3B2D27"/>
  <circle cx="39" cy="33" r="2.4" fill="#3B2D27"/>
  <ellipse cx="32" cy="39.5" rx="2.6" ry="1.9" fill="#3B2D27"/>
  <path d="M29 43q3 2.5 6 0" fill="none" stroke="#3B2D27" stroke-width="1.6" stroke-linecap="round"/>
</svg>"##;

const FROG: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64">
  <rect width="64" height="64" rx="18" fill="#E3F7E6"/>
  <circle cx="21" cy="24" r="7.5" fill="#7ACB72"/>
  <circle cx="43" cy="24" r="7.5" fill="#7ACB72"/>
  <ellipse cx="32" cy="38" rx="20" ry="16" fill="#7ACB72"/>
  <circle cx="21" cy="24" r="4.6" fill="#FFFDF8"/>
  <circle cx="43" cy="24" r="4.6" fill="#FFFDF8"/>
  <circle cx="21" cy="24" r="2" fill="#3B2D27"/>
  <circle cx="43" cy="24" r="2" fill="#3B2D27"/>
  <path d="M21 41q11 8 22 0" fill="none" stroke="#3F7A42" stroke-width="2.2" stroke-linecap="round"/>
</svg>"##;

pub(super) fn avatar_markup(id: &str) -> &'static str {
    match id {
        "bear" => BEAR,
        "frog" => FROG,
        _ => BUNNY,
    }
}

pub(super) fn avatar_view(id: &str, size: f32) -> impl IntoElement {
    svg(ImageSrc::svg_markup(avatar_markup(id)))
        .flex_none()
        .w(px(size))
        .h(px(size))
}
