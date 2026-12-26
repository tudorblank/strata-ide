use super::paint::{color, Color};

// The colors that mean the same everywhere. What only one part needs, it has itself

// around the map
pub const PANEL: Color = color(0x161616);
pub const RAISED: Color = color(0x202020);
pub const HOVER: Color = color(0x2B2B2B);
pub const EDGE: Color = color(0x2B2B2B);
pub const TEXT: Color = color(0xDBDBDB);
pub const DIM: Color = color(0x9B9B9B);
pub const FAINT: Color = color(0x8A8A8A);
pub const BRIGHT: Color = color(0xF0F0F0);
pub const ACCENT: Color = color(0x8CB4F5);
pub const DARK: Color = color(0x0E0E0E);

// Of code. In the order of the numbers in src/map/code.rs
pub const COLORS: [Color; 9] = [color(0xA9A9A9), color(0xC586A8), color(0xC9B27C), color(0x8A8A8A), color(0x8CB4F5), color(0x7ACEB0), color(0xEE94C2), color(0xC5D86D), color(0xF09A6C)];

// on the map
pub const OUT: Color = color(0x8CB4F5);
pub const IN: Color = color(0xF09A6C);
pub const FRESH: Color = color(0xE8C547);
pub const GONE: Color = color(0xEC7070);
pub const WARN: Color = color(0xD69A4C);
pub const WHITE: Color = color(0xF0F0F0);
pub const GREY: Color = color(0x8C8C8C);
