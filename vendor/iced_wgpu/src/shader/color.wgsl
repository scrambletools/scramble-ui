fn premultiply(color: vec4<f32>) -> vec4<f32> {
    return vec4(color.xyz * color.a, color.a);
}

fn unpack_color(data: vec2<u32>) -> vec4<f32> {
    return premultiply(unpack_u32(data));
}

fn unpack_u32(data: vec2<u32>) -> vec4<f32> {
    return vec4<f32>(
        half_to_float(data.x >> 16u),
        half_to_float(data.x),
        half_to_float(data.y >> 16u),
        half_to_float(data.y),
    );
}

// unpack2x16float needs half floats in hardware on Mesa's software driver.
fn half_to_float(half: u32) -> f32 {
    let sign = select(1.0, -1.0, (half & 0x8000u) != 0u);
    let magnitude = half & 0x7fffu;

    if magnitude < 0x400u {
        return sign * f32(magnitude) / 16777216.0;
    }

    return sign * bitcast<f32>((magnitude << 13u) + 0x38000000u);
}
