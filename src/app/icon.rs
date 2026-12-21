pub fn bitmap() -> ([u8; 128], [u32; 32 * 32]) {
    // Native 32-bit icon. CreateIcon consumes the XOR scan lines bottom first.
    let mut mask = [0xff_u8; 128];
    let mut pixels = [0_u32; 32 * 32];
    for y in 0..32_usize {
        for x in 0..32_usize {
            let dx = (x as f32 - 15.5).abs() - 6.0;
            let dy = (y as f32 - 15.5).abs() - 2.0;
            let r = dx.max(0.0).hypot(dy.max(0.0));
            if r > 9.0 {
                continue;
            }
            let lit = matches!(x,7..=9|13..=15|19..=21|25..=26)
                && (y as f32 - 15.5).abs() < [3.0, 6.0, 4.0, 2.0][(x.saturating_sub(7) / 6).min(3)];
            let i = (31 - y) * 32 + x;
            pixels[i] = if lit {
                0xfffafafa
            } else if r >= 7.0 {
                0xffb8dbfc
            } else {
                0xff101114
            };
            mask[i / 8] &= !(0x80 >> (x % 8));
        }
    }
    (mask, pixels)
}
