#version 450

layout(location = 0) in vec3 in_position;
layout(location = 0) out vec4 out_color;

layout(row_major, push_constant) uniform Draw {
    mat4 mvp;
    vec4 color;
} draw_data;

void main() {
    gl_Position = draw_data.mvp * vec4(in_position, 1.0);
    out_color = draw_data.color;
}
