#version 450

layout(set = 0, binding = 0) uniform sampler2DArray textures;
layout(row_major, set = 0, binding = 1) uniform Light {
    mat4 light_matrix;
} light;
layout(set = 0, binding = 2) uniform sampler2D shadow_map;
layout(location = 0) in vec3 in_color;
layout(location = 1) in vec2 in_uv;
layout(location = 2) in vec3 in_normal;
layout(location = 3) in vec3 in_world;
layout(location = 4) flat in int in_layer;
layout(location = 0) out vec4 out_color;

void main() {
    vec3 base = in_color * texture(textures, vec3(in_uv, float(in_layer))).rgb;
    if (length(in_normal) < 0.001) {
        out_color = vec4(base, 1.0);
        return;
    }
    vec3 normal = normalize(in_normal);
    vec3 to_light = normalize(vec3(5.0, 8.0, 6.0) - in_world);
    float diffuse = max(dot(normal, to_light), 0.0);
    vec4 shadow_clip = light.light_matrix * vec4(in_world, 1.0);
    float visibility = 1.0;
    if (shadow_clip.w > 0.0) {
        vec3 shadow_coord = shadow_clip.xyz / shadow_clip.w;
        vec2 uv = shadow_coord.xy * 0.5 + 0.5;
        if (all(greaterThanEqual(uv, vec2(0.0))) && all(lessThanEqual(uv, vec2(1.0)))
            && shadow_coord.z >= 0.0 && shadow_coord.z <= 1.0) {
            float bias = max(0.0015, 0.004 * (1.0 - diffuse));
            vec2 texel = 1.0 / vec2(textureSize(shadow_map, 0));
            visibility = 0.0;
            for (int x = -1; x <= 1; ++x) {
                for (int y = -1; y <= 1; ++y) {
                    float depth = texture(shadow_map, uv + vec2(x, y) * texel).r;
                    visibility += shadow_coord.z - bias <= depth ? 1.0 : 0.0;
                }
            }
            visibility /= 9.0;
        }
    }
    out_color = vec4(base * (0.32 + 0.68 * diffuse * visibility), 1.0);
}
