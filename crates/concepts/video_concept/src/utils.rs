use crate::consts::{TILE_H_U16, TILE_W_U16};

#[inline(always)]
pub const fn align_up_tile_w(px: u16) -> u16 {
    let mask = TILE_W_U16 - 1;
    px.saturating_add(mask) & !mask
}

#[inline(always)]
pub const fn align_up_tile_h(px: u16) -> u16 {
    let mask = TILE_H_U16 - 1;
    px.saturating_add(mask) & !mask
}

#[inline(always)]
pub const fn align_up_usize(value: usize, align: usize) -> usize {
    debug_assert!(align.is_power_of_two());
    let mask = align - 1;
    (value + mask) & !mask
}
