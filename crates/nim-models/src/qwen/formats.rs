use burn::cubecl::{self as cubecl, prelude::*};

// GGML block layouts and arithmetic follow Candle 0.11.1, MIT OR Apache-2.0.
#[cube]
pub fn decode_other(words: &[u32], row: u32, column: u32, width: u32, kind: u32) -> f32 {
    if kind == 2 || kind == 3 || kind == 6 || kind == 7 || kind == 8 {
        let index = column % 32;
        let block = (row * width + column) / 32;
        let block_size: u32 = if kind == 2 {
            18u32
        } else if kind == 3 {
            20u32
        } else if kind == 6 {
            22u32
        } else if kind == 7 {
            24u32
        } else {
            34u32
        };
        let base = block * block_size;
        let d = half(words, base);

        if kind == 8 {
            let q = byte(words, base + 2 + index);
            d * f32::cast_from(i32::cast_from(q ^ 128) - 128)
        } else {
            let affine = kind == 3 || kind == 7;
            let five = kind == 6 || kind == 7;
            let offset: u32 = if affine { 4u32 } else { 2u32 };
            let quant_offset: u32 = if five { offset + 4 } else { offset };
            let packed = byte(words, base + quant_offset + index % 16);
            let low = if index < 16 { packed & 15 } else { packed >> 4 };
            let high = if five {
                ((byte(words, base + offset + index / 8) >> (index % 8)) & 1) << 4
            } else {
                0u32
            };
            let q = i32::cast_from(low | high);

            if affine {
                d * f32::cast_from(q) + half(words, base + 2)
            } else {
                d * f32::cast_from(q - if five { 16 } else { 8 })
            }
        }
    } else {
        let index = column % 256;
        let block = (row * width + column) / 256;

        if kind == 10 {
            let base = block * 84;
            let scale = byte(words, base + index / 16);
            let quant = byte(words, base + 16 + (index / 128) * 32 + index % 32);
            let q = (quant >> (((index % 128) / 32) * 2)) & 3;
            half(words, base + 80) * f32::cast_from((scale & 15) * q) - half(words, base + 82) * f32::cast_from(scale >> 4)
        } else if kind == 11 {
            let base = block * 110;
            let group = index / 16;
            let lane = group % 4;
            let section = group / 4;
            let low = byte(words, base + 96 + lane + if section & 1 == 0 { 0u32 } else { 4u32 });
            let low = if section < 2 { low & 15 } else { low >> 4 };
            let high = (byte(words, base + 104 + lane) >> (section * 2)) & 3;
            let scale = i32::cast_from(low | (high << 4)) - 32;
            let half_index = index / 128;
            let part = (index % 128) / 32;
            let lane = index % 32;
            let quant = (byte(words, base + 32 + half_index * 32 + lane) >> (part * 2)) & 3;
            let mask = (byte(words, base + lane) >> (half_index * 4 + part)) & 1;
            let q = i32::cast_from(quant) - if mask == 0 { 4 } else { 0 };
            half(words, base + 108) * f32::cast_from(scale * q)
        } else {
            let base = block * 176;
            let group = index / 32;
            let scale = if group < 4 {
                byte(words, base + 4 + group) & 63
            } else {
                (byte(words, base + 8 + group) & 15) | ((byte(words, base + group) >> 6) << 4)
            };
            let min = if group < 4 {
                byte(words, base + 8 + group) & 63
            } else {
                (byte(words, base + 8 + group) >> 4) | ((byte(words, base + 4 + group) >> 6) << 4)
            };
            let packed = byte(words, base + 48 + (index / 64) * 32 + index % 32);
            let low = if group & 1 == 0 { packed & 15 } else { packed >> 4 };
            let high = ((byte(words, base + 16 + index % 32) >> group) & 1) << 4;
            half(words, base) * f32::cast_from(scale * (low | high)) - half(words, base + 2) * f32::cast_from(min)
        }
    }
}

#[cube]
fn byte(words: &[u32], index: u32) -> u32 {
    (words[usize::cast_from(index / 4)] >> ((index % 4) * 8)) & 255
}

#[cube]
fn half(words: &[u32], index: u32) -> f32 {
    let bits = byte(words, index) | (byte(words, index + 1) << 8);
    let sign = (bits & 32768) << 16;
    let exponent = (bits >> 10) & 31;
    let mantissa = bits & 1023;

    if exponent == 0 {
        let value = f32::cast_from(mantissa) * 0.000_000_059_604_645;
        if sign != 0 { -value } else { value }
    } else if exponent == 31 {
        f32::reinterpret(sign | 0x7f800000 | (mantissa << 13))
    } else {
        f32::reinterpret(sign | ((exponent + 112) << 23) | (mantissa << 13))
    }
}
