#version 450

layout(row_major, set = 0, binding = 1) uniform Light {
    mat4 light_matrix;
} light;

layout(location = 0) in vec3 in_position;

void main() {
    gl_Position = light.light_matrix * vec4(in_position, 1.0);
}
