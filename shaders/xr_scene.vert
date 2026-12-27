#version 450

layout(location = 0) in vec3 in_position;
layout(location = 1) in vec2 in_uv;
layout(location = 2) in vec3 in_normal;
layout(location = 0) out vec3 out_color;
layout(location = 1) out vec2 out_uv;
layout(location = 2) out vec3 out_normal;
layout(location = 3) out vec3 out_world;
layout(location = 4) flat out int out_layer;

layout(row_major, push_constant) uniform Draw {
    mat4 mvp;
    vec4 color;
} draw_data;

void main() {
    gl_Position = draw_data.mvp * vec4(in_position, 1.0);
    out_color = draw_data.color.rgb;
    out_uv = in_uv;
    out_normal = in_normal;
    out_world = in_position;
    out_layer = int(draw_data.color.a + 0.5);
}
