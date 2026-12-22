// The look of a film, on the HDR scene before the tonemap: white balance, contrast around middle
// grey, warm highlights and cool shadows, less colour in bright light, a vignette and grain. For
// shaders that declare `look`: the grade's own, and TAA's, which grades on its way out.

struct Look {
    // exposure, contrast, saturation, how much bright light loses its colour
    tone: vec4<f32>,
    // white balance, and the strength of the vignette
    white: vec4<f32>,
    // tint of the shadows, and the strength of the grain
    shadows: vec4<f32>,
    // tint of the highlights, and the time in seconds
    highlights: vec4<f32>,
}

const LUMINANCE: vec3<f32> = vec3<f32>(0.2126, 0.7152, 0.0722);
// Middle grey: contrast turns around it.
const GREY: f32 = 0.18;

// A number from 0 to 1 that changes from pixel to pixel and frame to frame (a PCG hash, which
// shows no pattern at large coordinates, unlike one from `sin`).
fn noise(p: vec2<f32>, t: f32) -> f32 {
    var h = u32(p.x) * 1973u + u32(p.y) * 9277u + u32(t * 60.0) * 26699u;
    h = h * 747796405u + 2891336453u;
    h = ((h >> ((h >> 28u) + 4u)) ^ h) * 277803737u;
    h = (h >> 22u) ^ h;
    return f32(h) / 4294967295.0;
}

// `c` graded by `look`, at pixel `at` of a picture `size` pixels large.
fn graded(color: vec3<f32>, at: vec2<f32>, size: vec2<f32>) -> vec3<f32> {
    var c = max(color, vec3<f32>(0.0)) * look.tone.x * look.white.rgb;

    // Contrast in stops around middle grey, which keeps the colour of each pixel.
    let lum = max(dot(c, LUMINANCE), 1e-5);
    let stops = log2(lum / GREY) * look.tone.y;
    c *= GREY * exp2(stops) / lum;

    // Cool shadows, warm highlights.
    c *= mix(look.shadows.rgb, look.highlights.rgb, smoothstep(-5.0, 2.5, stops));

    // Less colour overall, and much less in bright light, which the tonemap would oversaturate.
    let grey = dot(c, LUMINANCE);
    let saturation = look.tone.z * (1.0 - look.tone.w * smoothstep(0.8, 6.0, grey));
    c = max(mix(vec3<f32>(grey), c, saturation), vec3<f32>(0.0));

    // Darker towards the corners.
    let from_middle = (at / size - 0.5) * vec2<f32>(size.x / size.y, 1.0);
    c *= 1.0 - look.white.w * smoothstep(0.35, 1.0, length(from_middle));

    // Grain, strongest in the middle tones, as on film.
    let grain = (noise(at, look.highlights.w) - 0.5) * look.shadows.w;
    c *= 1.0 + grain * (1.0 - smoothstep(0.0, 2.0, grey)) * 2.0;

    return c;
}
