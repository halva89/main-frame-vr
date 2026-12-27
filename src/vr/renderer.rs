use crate::core::scene::Scene;
use crate::math::{Mat4, Vec3};
use crate::render::mesh::TextureMode;
use crate::vr::camera;
use crate::vr::shadow::{self, ShadowMap};
use crate::vr::texture::SceneTextures;
use ash::util::read_spv;
use ash::vk::{self, Handle};
use openxr as xr;
use std::io::Cursor;

#[repr(C)]
struct PushConstants {
    mvp: [[f32; 4]; 4],
    color: [f32; 4],
}

struct Draw {
    first_index: u32,
    index_count: u32,
    vertex_offset: i32,
    color: [f32; 4],
}

pub(super) struct XrRenderer<'a> {
    device: &'a ash::Device,
    queue: vk::Queue,
    width: u32,
    height: u32,
    render_pass: vk::RenderPass,
    pipeline_layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    depth_image: vk::Image,
    depth_memory: vk::DeviceMemory,
    depth_views: Vec<vk::ImageView>,
    color_views: Vec<[vk::ImageView; 2]>,
    framebuffers: Vec<[vk::Framebuffer; 2]>,
    command_pool: vk::CommandPool,
    command_buffer: vk::CommandBuffer,
    fence: vk::Fence,
    vertex_buffer: vk::Buffer,
    vertex_memory: vk::DeviceMemory,
    index_buffer: vk::Buffer,
    index_memory: vk::DeviceMemory,
    draws: Vec<Draw>,
    textures: Option<SceneTextures>,
    shadow: Option<ShadowMap>,
}

impl<'a> XrRenderer<'a> {
    pub(super) unsafe fn new(
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        device: &'a ash::Device,
        queue_family: u32,
        images: &[u64],
        format: vk::Format,
        width: u32,
        height: u32,
        scene: &Scene,
    ) -> Result<Self, String> {
        let mut renderer = Self {
            device,
            queue: device.get_device_queue(queue_family, 0),
            width,
            height,
            render_pass: vk::RenderPass::null(),
            pipeline_layout: vk::PipelineLayout::null(),
            pipeline: vk::Pipeline::null(),
            depth_image: vk::Image::null(),
            depth_memory: vk::DeviceMemory::null(),
            depth_views: Vec::new(),
            color_views: Vec::new(),
            framebuffers: Vec::new(),
            command_pool: vk::CommandPool::null(),
            command_buffer: vk::CommandBuffer::null(),
            fence: vk::Fence::null(),
            vertex_buffer: vk::Buffer::null(),
            vertex_memory: vk::DeviceMemory::null(),
            index_buffer: vk::Buffer::null(),
            index_memory: vk::DeviceMemory::null(),
            draws: Vec::new(),
            textures: None,
            shadow: None,
        };
        renderer.init(instance, physical, queue_family, images, format, scene)?;
        Ok(renderer)
    }

    unsafe fn init(
        &mut self,
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        queue_family: u32,
        images: &[u64],
        format: vk::Format,
        scene: &Scene,
    ) -> Result<(), String> {
        let depth_format = [vk::Format::D32_SFLOAT, vk::Format::D16_UNORM]
            .into_iter()
            .find(|&candidate| {
                instance
                    .get_physical_device_format_properties(physical, candidate)
                    .optimal_tiling_features
                    .contains(vk::FormatFeatureFlags::DEPTH_STENCIL_ATTACHMENT)
            })
            .ok_or("XR GPU has no supported depth format")?;

        let color = vk::AttachmentDescription::default()
            .format(format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let depth = vk::AttachmentDescription::default()
            .format(depth_format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let color_ref = [vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)];
        let depth_ref = vk::AttachmentReference::default()
            .attachment(1)
            .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let subpasses = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color_ref)
            .depth_stencil_attachment(&depth_ref)];
        let dependencies = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
        self.render_pass = self
            .device
            .create_render_pass(
                &vk::RenderPassCreateInfo::default()
                    .attachments(&[color, depth])
                    .subpasses(&subpasses)
                    .dependencies(&dependencies),
                None,
            )
            .map_err(|error| format!("XR render pass: {error:?}"))?;

        self.shadow = Some(ShadowMap::new(instance, physical, self.device)?);
        let shadow_map = self.shadow.as_ref().unwrap();
        self.textures = Some(SceneTextures::new(
            instance,
            physical,
            self.device,
            queue_family,
            scene,
            shadow_map.view,
            shadow_map.sampler,
            &shadow::light_matrix(),
        )?);
        let texture_layout = self.textures.as_ref().unwrap().layout;
        let push_range = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX)
            .offset(0)
            .size(std::mem::size_of::<PushConstants>() as u32)];
        self.pipeline_layout = self
            .device
            .create_pipeline_layout(
                &vk::PipelineLayoutCreateInfo::default()
                    .push_constant_ranges(&push_range)
                    .set_layouts(&[texture_layout]),
                None,
            )
            .map_err(|error| format!("XR pipeline layout: {error:?}"))?;
        self.create_pipeline()?;
        self.shadow
            .as_mut()
            .unwrap()
            .create_pipeline(self.pipeline_layout)?;

        let depth_info = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(depth_format)
            .extent(vk::Extent3D {
                width: self.width,
                height: self.height,
                depth: 1,
            })
            .mip_levels(1)
            .array_layers(2)
            .samples(vk::SampleCountFlags::TYPE_1)
            .tiling(vk::ImageTiling::OPTIMAL)
            .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT)
            .sharing_mode(vk::SharingMode::EXCLUSIVE);
        self.depth_image = self
            .device
            .create_image(&depth_info, None)
            .map_err(|error| format!("XR depth image: {error:?}"))?;
        let requirements = self.device.get_image_memory_requirements(self.depth_image);
        let memory_type = find_memory_type(
            instance,
            physical,
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        self.depth_memory = self
            .device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .map_err(|error| format!("XR depth memory: {error:?}"))?;
        self.device
            .bind_image_memory(self.depth_image, self.depth_memory, 0)
            .map_err(|error| format!("XR depth binding: {error:?}"))?;
        for eye in 0..2 {
            let view = self
                .device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(self.depth_image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(depth_format)
                        .subresource_range(
                            vk::ImageSubresourceRange::default()
                                .aspect_mask(vk::ImageAspectFlags::DEPTH)
                                .level_count(1)
                                .base_array_layer(eye)
                                .layer_count(1),
                        ),
                    None,
                )
                .map_err(|error| format!("XR depth view: {error:?}"))?;
            self.depth_views.push(view);
        }

        for &raw in images {
            let image = vk::Image::from_raw(raw);
            let mut pair = [vk::ImageView::null(); 2];
            for eye in 0..2 {
                pair[eye] = self
                    .device
                    .create_image_view(
                        &vk::ImageViewCreateInfo::default()
                            .image(image)
                            .view_type(vk::ImageViewType::TYPE_2D)
                            .format(format)
                            .subresource_range(
                                vk::ImageSubresourceRange::default()
                                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                                    .level_count(1)
                                    .base_array_layer(eye as u32)
                                    .layer_count(1),
                            ),
                        None,
                    )
                    .map_err(|error| format!("XR color view: {error:?}"))?;
            }
            self.color_views.push(pair);
            let mut frame_pair = [vk::Framebuffer::null(); 2];
            for eye in 0..2 {
                let attachments = [pair[eye], self.depth_views[eye]];
                frame_pair[eye] = self
                    .device
                    .create_framebuffer(
                        &vk::FramebufferCreateInfo::default()
                            .render_pass(self.render_pass)
                            .attachments(&attachments)
                            .width(self.width)
                            .height(self.height)
                            .layers(1),
                        None,
                    )
                    .map_err(|error| format!("XR framebuffer: {error:?}"))?;
            }
            self.framebuffers.push(frame_pair);
        }

        let (vertices, indices) = self.collect_geometry(scene);
        (self.vertex_buffer, self.vertex_memory) = create_host_buffer(
            instance,
            physical,
            self.device,
            &vertices,
            vk::BufferUsageFlags::VERTEX_BUFFER,
        )?;
        (self.index_buffer, self.index_memory) = create_host_buffer(
            instance,
            physical,
            self.device,
            &indices,
            vk::BufferUsageFlags::INDEX_BUFFER,
        )?;
        self.command_pool = self
            .device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default()
                    .queue_family_index(queue_family)
                    .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
                None,
            )
            .map_err(|error| format!("XR command pool: {error:?}"))?;
        self.command_buffer = self
            .device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(self.command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
            .map_err(|error| format!("XR command buffer: {error:?}"))?[0];
        self.fence = self
            .device
            .create_fence(&vk::FenceCreateInfo::default(), None)
            .map_err(|error| format!("XR fence: {error:?}"))?;
        Ok(())
    }

    unsafe fn create_pipeline(&mut self) -> Result<(), String> {
        let vert_code = read_spv(&mut Cursor::new(include_bytes!(
            "../../shaders/xr_scene.vert.spv"
        )))
        .map_err(|error| format!("XR vertex shader: {error}"))?;
        let frag_code = read_spv(&mut Cursor::new(include_bytes!(
            "../../shaders/xr_scene.frag.spv"
        )))
        .map_err(|error| format!("XR fragment shader: {error}"))?;
        let vert = self
            .device
            .create_shader_module(
                &vk::ShaderModuleCreateInfo::default().code(&vert_code),
                None,
            )
            .map_err(|error| format!("XR vertex module: {error:?}"))?;
        let frag = match self.device.create_shader_module(
            &vk::ShaderModuleCreateInfo::default().code(&frag_code),
            None,
        ) {
            Ok(module) => module,
            Err(error) => {
                self.device.destroy_shader_module(vert, None);
                return Err(format!("XR fragment module: {error:?}"));
            }
        };
        let stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert)
                .name(c"main"),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag)
                .name(c"main"),
        ];
        let bindings = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attributes = [
            vk::VertexInputAttributeDescription::default()
                .location(0)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .location(1)
                .binding(0)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(12),
            vk::VertexInputAttributeDescription::default()
                .location(2)
                .binding(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(20),
        ];
        let vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bindings)
            .vertex_attribute_descriptions(&attributes);
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let raster = vk::PipelineRasterizationStateCreateInfo::default()
            .polygon_mode(vk::PolygonMode::FILL)
            .cull_mode(vk::CullModeFlags::NONE)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .line_width(1.0);
        let multisample = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let depth = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS);
        let blend_attachments = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend =
            vk::PipelineColorBlendStateCreateInfo::default().attachments(&blend_attachments);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let info = [vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&vertex_input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&multisample)
            .depth_stencil_state(&depth)
            .color_blend_state(&blend)
            .dynamic_state(&dynamic)
            .layout(self.pipeline_layout)
            .render_pass(self.render_pass)
            .subpass(0)];
        let pipeline = self
            .device
            .create_graphics_pipelines(vk::PipelineCache::null(), &info, None)
            .map_err(|(_, error)| format!("XR graphics pipeline: {error:?}"));
        self.device.destroy_shader_module(vert, None);
        self.device.destroy_shader_module(frag, None);
        self.pipeline = pipeline?[0];
        Ok(())
    }

    fn collect_geometry(&mut self, scene: &Scene) -> (Vec<u8>, Vec<u8>) {
        let mut vertices = Vec::<f32>::new();
        let mut indices = Vec::<u32>::new();
        for object in scene.get_objects() {
            if object.mesh.vertices.is_empty() || object.mesh.indices.is_empty() {
                continue;
            }
            let first_index = indices.len() as u32;
            let vertex_offset = (vertices.len() / 8) as i32;
            let (layer, aspect) = self
                .textures
                .as_ref()
                .unwrap()
                .layer(object.mesh.texture.as_deref());
            let m = &object.mesh;
            for (index, position) in m.vertices.chunks_exact(3).enumerate() {
                let world = object.transform.model.transform(&Vec3::new(
                    position[0],
                    position[1],
                    position[2],
                ));
                vertices.extend_from_slice(&[world.x, world.y, world.z]);
                let mut u = m.uvs.get(index * 2).copied().unwrap_or(0.0);
                let mut v = m.uvs.get(index * 2 + 1).copied().unwrap_or(0.0);
                if m.texture_mode == TextureMode::Fill {
                    if aspect > 1.0 {
                        u = u / aspect + (1.0 - 1.0 / aspect) * 0.5;
                    } else {
                        v = v * aspect + (1.0 - aspect) * 0.5;
                    }
                }
                vertices.extend_from_slice(&[u, v]);
                let n = &m.normals;
                let normal = if index * 3 + 2 < n.len() {
                    transform_normal(
                        &object.transform.model,
                        [n[index * 3], n[index * 3 + 1], n[index * 3 + 2]],
                    )
                } else {
                    [0.0, 0.0, 0.0]
                };
                vertices.extend_from_slice(&normal);
            }
            indices.extend_from_slice(&object.mesh.indices);
            let rgb = object.color.as_array();
            self.draws.push(Draw {
                first_index,
                index_count: object.mesh.indices.len() as u32,
                vertex_offset,
                color: [rgb[0], rgb[1], rgb[2], layer as f32],
            });
        }
        let vertex_bytes = unsafe {
            std::slice::from_raw_parts(vertices.as_ptr().cast::<u8>(), vertices.len() * 4)
        }
        .to_vec();
        let index_bytes =
            unsafe { std::slice::from_raw_parts(indices.as_ptr().cast::<u8>(), indices.len() * 4) }
                .to_vec();
        (vertex_bytes, index_bytes)
    }

    pub(super) unsafe fn render(
        &mut self,
        image_index: usize,
        views: &[xr::View],
        origin_pose: &Mat4,
        base_view: &Mat4,
        background: [f32; 3],
    ) -> Result<(), String> {
        if views.len() != 2 || image_index >= self.framebuffers.len() {
            return Err("XR swapchain returned invalid stereo image".into());
        }
        self.device
            .reset_command_pool(self.command_pool, vk::CommandPoolResetFlags::empty())
            .map_err(|error| format!("XR command reset: {error:?}"))?;
        self.device
            .begin_command_buffer(
                self.command_buffer,
                &vk::CommandBufferBeginInfo::default()
                    .flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT),
            )
            .map_err(|error| format!("XR command begin: {error:?}"))?;
        let area = vk::Rect2D::default()
            .offset(vk::Offset2D { x: 0, y: 0 })
            .extent(vk::Extent2D {
                width: self.width,
                height: self.height,
            });
        let clear = [
            vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [background[0], background[1], background[2], 1.0],
                },
            },
            vk::ClearValue {
                depth_stencil: vk::ClearDepthStencilValue {
                    depth: 1.0,
                    stencil: 0,
                },
            },
        ];
        let shadow_map = self.shadow.as_ref().unwrap();
        let shadow_area = vk::Rect2D::default().extent(vk::Extent2D {
            width: shadow::SIZE,
            height: shadow::SIZE,
        });
        let shadow_clear = [vk::ClearValue {
            depth_stencil: vk::ClearDepthStencilValue {
                depth: 1.0,
                stencil: 0,
            },
        }];
        self.device.cmd_begin_render_pass(
            self.command_buffer,
            &vk::RenderPassBeginInfo::default()
                .render_pass(shadow_map.pass)
                .framebuffer(shadow_map.framebuffer)
                .render_area(shadow_area)
                .clear_values(&shadow_clear),
            vk::SubpassContents::INLINE,
        );
        self.device.cmd_set_viewport(
            self.command_buffer,
            0,
            &[vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: shadow::SIZE as f32,
                height: shadow::SIZE as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            }],
        );
        self.device
            .cmd_set_scissor(self.command_buffer, 0, &[shadow_area]);
        self.device
            .cmd_set_depth_bias(self.command_buffer, 1.25, 0.0, 1.75);
        self.device.cmd_bind_pipeline(
            self.command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            shadow_map.pipeline,
        );
        self.device.cmd_bind_descriptor_sets(
            self.command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            self.pipeline_layout,
            0,
            &[self.textures.as_ref().unwrap().set],
            &[],
        );
        self.device
            .cmd_bind_vertex_buffers(self.command_buffer, 0, &[self.vertex_buffer], &[0]);
        self.device.cmd_bind_index_buffer(
            self.command_buffer,
            self.index_buffer,
            0,
            vk::IndexType::UINT32,
        );
        for draw in &self.draws {
            self.device.cmd_draw_indexed(
                self.command_buffer,
                draw.index_count,
                1,
                draw.first_index,
                draw.vertex_offset,
                0,
            );
        }
        self.device.cmd_end_render_pass(self.command_buffer);
        for eye in 0..2 {
            let pass = vk::RenderPassBeginInfo::default()
                .render_pass(self.render_pass)
                .framebuffer(self.framebuffers[image_index][eye])
                .render_area(area)
                .clear_values(&clear);
            self.device.cmd_begin_render_pass(
                self.command_buffer,
                &pass,
                vk::SubpassContents::INLINE,
            );
            self.device.cmd_set_viewport(
                self.command_buffer,
                0,
                &[vk::Viewport {
                    x: 0.0,
                    y: 0.0,
                    width: self.width as f32,
                    height: self.height as f32,
                    min_depth: 0.0,
                    max_depth: 1.0,
                }],
            );
            self.device.cmd_set_scissor(self.command_buffer, 0, &[area]);
            self.device.cmd_bind_pipeline(
                self.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline,
            );
            self.device.cmd_bind_descriptor_sets(
                self.command_buffer,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout,
                0,
                &[self.textures.as_ref().unwrap().set],
                &[],
            );
            self.device.cmd_bind_vertex_buffers(
                self.command_buffer,
                0,
                &[self.vertex_buffer],
                &[0],
            );
            self.device.cmd_bind_index_buffer(
                self.command_buffer,
                self.index_buffer,
                0,
                vk::IndexType::UINT32,
            );
            let tracked = camera::view(views[eye].pose);
            let view = Mat4::multiply(&Mat4::multiply(&tracked, origin_pose), base_view);
            let projection = camera::projection(views[eye].fov, 0.05, 1000.0);
            let view_projection = Mat4::multiply(&projection, &view);
            for draw in &self.draws {
                let push = PushConstants {
                    mvp: view_projection.data,
                    color: draw.color,
                };
                let bytes = std::slice::from_raw_parts(
                    (&push as *const PushConstants).cast::<u8>(),
                    std::mem::size_of::<PushConstants>(),
                );
                self.device.cmd_push_constants(
                    self.command_buffer,
                    self.pipeline_layout,
                    vk::ShaderStageFlags::VERTEX,
                    0,
                    bytes,
                );
                self.device.cmd_draw_indexed(
                    self.command_buffer,
                    draw.index_count,
                    1,
                    draw.first_index,
                    draw.vertex_offset,
                    0,
                );
            }
            self.device.cmd_end_render_pass(self.command_buffer);
        }
        self.device
            .end_command_buffer(self.command_buffer)
            .map_err(|error| format!("XR command end: {error:?}"))?;
        self.device
            .reset_fences(&[self.fence])
            .map_err(|error| format!("XR fence reset: {error:?}"))?;
        let buffers = [self.command_buffer];
        self.device
            .queue_submit(
                self.queue,
                &[vk::SubmitInfo::default().command_buffers(&buffers)],
                self.fence,
            )
            .map_err(|error| format!("XR queue submit: {error:?}"))?;
        self.device
            .wait_for_fences(&[self.fence], true, u64::MAX)
            .map_err(|error| format!("XR GPU wait: {error:?}"))?;
        Ok(())
    }
}

impl Drop for XrRenderer<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.fence != vk::Fence::null() {
                self.device.destroy_fence(self.fence, None);
            }
            if self.command_pool != vk::CommandPool::null() {
                self.device.destroy_command_pool(self.command_pool, None);
            }
            if self.vertex_buffer != vk::Buffer::null() {
                self.device.destroy_buffer(self.vertex_buffer, None);
            }
            if self.vertex_memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.vertex_memory, None);
            }
            if self.index_buffer != vk::Buffer::null() {
                self.device.destroy_buffer(self.index_buffer, None);
            }
            if self.index_memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.index_memory, None);
            }
            for pair in &self.framebuffers {
                for &framebuffer in pair {
                    if framebuffer != vk::Framebuffer::null() {
                        self.device.destroy_framebuffer(framebuffer, None);
                    }
                }
            }
            for pair in &self.color_views {
                for &view in pair {
                    if view != vk::ImageView::null() {
                        self.device.destroy_image_view(view, None);
                    }
                }
            }
            for &view in &self.depth_views {
                self.device.destroy_image_view(view, None);
            }
            if self.depth_image != vk::Image::null() {
                self.device.destroy_image(self.depth_image, None);
            }
            if self.depth_memory != vk::DeviceMemory::null() {
                self.device.free_memory(self.depth_memory, None);
            }
            if self.pipeline != vk::Pipeline::null() {
                self.device.destroy_pipeline(self.pipeline, None);
            }
            if self.pipeline_layout != vk::PipelineLayout::null() {
                self.device
                    .destroy_pipeline_layout(self.pipeline_layout, None);
            }
            if self.render_pass != vk::RenderPass::null() {
                self.device.destroy_render_pass(self.render_pass, None);
            }
            self.textures.take();
            self.shadow.take();
        }
    }
}

fn transform_normal(model: &Mat4, normal: [f32; 3]) -> [f32; 3] {
    let m = &model.data;
    let determinant = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if determinant.abs() < 1e-10 {
        return normal;
    }
    let inverse = 1.0 / determinant;
    let result = [
        ((m[1][1] * m[2][2] - m[1][2] * m[2][1]) * normal[0]
            + (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * normal[1]
            + (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * normal[2])
            * inverse,
        ((m[0][2] * m[2][1] - m[0][1] * m[2][2]) * normal[0]
            + (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * normal[1]
            + (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * normal[2])
            * inverse,
        ((m[0][1] * m[1][2] - m[0][2] * m[1][1]) * normal[0]
            + (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * normal[1]
            + (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * normal[2])
            * inverse,
    ];
    let len = (result[0] * result[0] + result[1] * result[1] + result[2] * result[2]).sqrt();
    if len > 1e-8 {
        [result[0] / len, result[1] / len, result[2] / len]
    } else {
        [0.0, 0.0, 0.0]
    }
}

unsafe fn create_host_buffer(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    device: &ash::Device,
    bytes: &[u8],
    usage: vk::BufferUsageFlags,
) -> Result<(vk::Buffer, vk::DeviceMemory), String> {
    let size = bytes.len().max(4) as u64;
    let buffer = device
        .create_buffer(
            &vk::BufferCreateInfo::default()
                .size(size)
                .usage(usage)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )
        .map_err(|error| format!("XR mesh buffer: {error:?}"))?;
    let requirements = device.get_buffer_memory_requirements(buffer);
    let memory_type = find_memory_type(
        instance,
        physical,
        requirements.memory_type_bits,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    )?;
    let memory = device
        .allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(memory_type),
            None,
        )
        .map_err(|error| format!("XR mesh memory: {error:?}"))?;
    device
        .bind_buffer_memory(buffer, memory, 0)
        .map_err(|error| format!("XR mesh binding: {error:?}"))?;
    if !bytes.is_empty() {
        let ptr = device
            .map_memory(memory, 0, size, vk::MemoryMapFlags::empty())
            .map_err(|error| format!("XR mesh mapping: {error:?}"))?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>(), bytes.len());
        device.unmap_memory(memory);
    }
    Ok((buffer, memory))
}

unsafe fn find_memory_type(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    allowed: u32,
    flags: vk::MemoryPropertyFlags,
) -> Result<u32, String> {
    let properties = instance.get_physical_device_memory_properties(physical);
    (0..properties.memory_type_count)
        .find(|&index| {
            (allowed & (1 << index)) != 0
                && properties.memory_types[index as usize]
                    .property_flags
                    .contains(flags)
        })
        .ok_or_else(|| format!("XR GPU has no memory type for {flags:?}"))
}
