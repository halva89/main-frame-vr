use crate::core::scene::Scene;
use crate::math::Mat4;
use ash::vk;
use image::{imageops::FilterType, RgbaImage};
use std::collections::HashMap;

/// One array texture and descriptor for all scene materials. Layer zero is white.
pub(super) struct SceneTextures {
    device: ash::Device,
    pub(super) layout: vk::DescriptorSetLayout,
    pub(super) set: vk::DescriptorSet,
    pool: vk::DescriptorPool,
    image: vk::Image,
    memory: vk::DeviceMemory,
    view: vk::ImageView,
    sampler: vk::Sampler,
    light_buffer: vk::Buffer,
    light_memory: vk::DeviceMemory,
    layers: HashMap<String, (u32, f32)>,
}

impl SceneTextures {
    pub(super) unsafe fn new(
        instance: &ash::Instance,
        physical: vk::PhysicalDevice,
        device: &ash::Device,
        queue_family: u32,
        scene: &Scene,
        shadow_view: vk::ImageView,
        shadow_sampler: vk::Sampler,
        light_matrix: &Mat4,
    ) -> Result<Self, String> {
        let binding = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
            vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT),
        ];
        let layout = device
            .create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default().bindings(&binding),
                None,
            )
            .map_err(|e| format!("XR texture layout: {e:?}"))?;
        let sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(2),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1),
        ];
        let pool = device
            .create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default()
                    .max_sets(1)
                    .pool_sizes(&sizes),
                None,
            )
            .map_err(|e| format!("XR texture pool: {e:?}"))?;
        let set = device
            .allocate_descriptor_sets(
                &vk::DescriptorSetAllocateInfo::default()
                    .descriptor_pool(pool)
                    .set_layouts(&[layout]),
            )
            .map_err(|e| format!("XR texture set: {e:?}"))?[0];

        let mut sources: Vec<RgbaImage> = vec![RgbaImage::from_pixel(
            1,
            1,
            image::Rgba([255, 255, 255, 255]),
        )];
        let mut layers = HashMap::new();
        for object in scene.get_objects() {
            if let Some(path) = &object.mesh.texture {
                if layers.contains_key(path) {
                    continue;
                }
                let pixels = match &object.mesh.texture_pixels {
                    Some(pixels) => pixels.as_ref().clone(),
                    None => image::open(path)
                        .map_err(|e| format!("XR texture {path}: {e}"))?
                        .into_rgba8(),
                };
                let aspect = pixels.width() as f32 / pixels.height() as f32;
                layers.insert(path.clone(), (sources.len() as u32, aspect));
                sources.push(pixels);
            }
        }
        let width = sources.iter().map(RgbaImage::width).max().unwrap();
        let height = sources.iter().map(RgbaImage::height).max().unwrap();
        let layer_size = (width as usize) * (height as usize) * 4;
        let mut bytes = Vec::with_capacity(layer_size * sources.len());
        for image in &sources {
            let resized = image::imageops::resize(image, width, height, FilterType::Triangle);
            bytes.extend_from_slice(resized.as_raw());
        }
        let (staging, staging_memory) = create_staging(instance, physical, device, &bytes)?;
        let image = device
            .create_image(
                &vk::ImageCreateInfo::default()
                    .image_type(vk::ImageType::TYPE_2D)
                    .format(vk::Format::R8G8B8A8_SRGB)
                    .extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
                    .mip_levels(1)
                    .array_layers(sources.len() as u32)
                    .samples(vk::SampleCountFlags::TYPE_1)
                    .tiling(vk::ImageTiling::OPTIMAL)
                    .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
                    .sharing_mode(vk::SharingMode::EXCLUSIVE),
                None,
            )
            .map_err(|e| format!("XR texture image: {e:?}"))?;
        let requirements = device.get_image_memory_requirements(image);
        let memory_type = memory_type(
            instance,
            physical,
            requirements.memory_type_bits,
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        let memory = device
            .allocate_memory(
                &vk::MemoryAllocateInfo::default()
                    .allocation_size(requirements.size)
                    .memory_type_index(memory_type),
                None,
            )
            .map_err(|e| format!("XR texture memory: {e:?}"))?;
        device
            .bind_image_memory(image, memory, 0)
            .map_err(|e| format!("XR texture bind: {e:?}"))?;

        let command_pool = device
            .create_command_pool(
                &vk::CommandPoolCreateInfo::default().queue_family_index(queue_family),
                None,
            )
            .map_err(|e| format!("XR texture command pool: {e:?}"))?;
        let command = device
            .allocate_command_buffers(
                &vk::CommandBufferAllocateInfo::default()
                    .command_pool(command_pool)
                    .level(vk::CommandBufferLevel::PRIMARY)
                    .command_buffer_count(1),
            )
            .map_err(|e| format!("XR texture command buffer: {e:?}"))?[0];
        device
            .begin_command_buffer(command, &vk::CommandBufferBeginInfo::default())
            .map_err(|e| format!("XR texture command begin: {e:?}"))?;
        let range = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::COLOR)
            .level_count(1)
            .layer_count(sources.len() as u32);
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[vk::ImageMemoryBarrier::default()
                .image(image)
                .subresource_range(range)
                .old_layout(vk::ImageLayout::UNDEFINED)
                .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE)],
        );
        let copies: Vec<_> = (0..sources.len())
            .map(|layer| {
                vk::BufferImageCopy::default()
                    .buffer_offset((layer * layer_size) as u64)
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(vk::ImageAspectFlags::COLOR)
                            .base_array_layer(layer as u32)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width,
                        height,
                        depth: 1,
                    })
            })
            .collect();
        device.cmd_copy_buffer_to_image(
            command,
            staging,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &copies,
        );
        device.cmd_pipeline_barrier(
            command,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[vk::ImageMemoryBarrier::default()
                .image(image)
                .subresource_range(range)
                .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
                .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                .dst_access_mask(vk::AccessFlags::SHADER_READ)],
        );
        device
            .end_command_buffer(command)
            .map_err(|e| format!("XR texture command end: {e:?}"))?;
        let queue = device.get_device_queue(queue_family, 0);
        device
            .queue_submit(
                queue,
                &[vk::SubmitInfo::default().command_buffers(&[command])],
                vk::Fence::null(),
            )
            .map_err(|e| format!("XR texture upload: {e:?}"))?;
        device
            .queue_wait_idle(queue)
            .map_err(|e| format!("XR texture wait: {e:?}"))?;
        device.destroy_command_pool(command_pool, None);
        device.destroy_buffer(staging, None);
        device.free_memory(staging_memory, None);

        let view = device
            .create_image_view(
                &vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
                    .format(vk::Format::R8G8B8A8_SRGB)
                    .subresource_range(range),
                None,
            )
            .map_err(|e| format!("XR texture view: {e:?}"))?;
        let sampler = device
            .create_sampler(
                &vk::SamplerCreateInfo::default()
                    .mag_filter(vk::Filter::LINEAR)
                    .min_filter(vk::Filter::LINEAR)
                    .mipmap_mode(vk::SamplerMipmapMode::NEAREST)
                    .address_mode_u(vk::SamplerAddressMode::REPEAT)
                    .address_mode_v(vk::SamplerAddressMode::REPEAT)
                    .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE),
                None,
            )
            .map_err(|e| format!("XR texture sampler: {e:?}"))?;
        let light_bytes = std::slice::from_raw_parts(light_matrix.data.as_ptr().cast::<u8>(), 64);
        let (light_buffer, light_memory) = create_staging(instance, physical, device, light_bytes)?;
        let info = [vk::DescriptorImageInfo::default()
            .sampler(sampler)
            .image_view(view)
            .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)];
        let shadow_info = [vk::DescriptorImageInfo::default()
            .sampler(shadow_sampler)
            .image_view(shadow_view)
            .image_layout(vk::ImageLayout::DEPTH_STENCIL_READ_ONLY_OPTIMAL)];
        let light_info = [vk::DescriptorBufferInfo::default()
            .buffer(light_buffer)
            .range(64)];
        device.update_descriptor_sets(
            &[
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&info),
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(1)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .buffer_info(&light_info),
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(2)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(&shadow_info),
            ],
            &[],
        );
        println!("[XR] Loaded {} material textures", layers.len());
        Ok(Self {
            device: device.clone(),
            layout,
            set,
            pool,
            image,
            memory,
            view,
            sampler,
            light_buffer,
            light_memory,
            layers,
        })
    }

    pub(super) fn layer(&self, path: Option<&str>) -> (u32, f32) {
        path.and_then(|path| self.layers.get(path).copied())
            .unwrap_or((0, 1.0))
    }
}

impl Drop for SceneTextures {
    fn drop(&mut self) {
        unsafe {
            self.device.destroy_sampler(self.sampler, None);
            self.device.destroy_buffer(self.light_buffer, None);
            self.device.free_memory(self.light_memory, None);
            self.device.destroy_image_view(self.view, None);
            self.device.destroy_image(self.image, None);
            self.device.free_memory(self.memory, None);
            self.device.destroy_descriptor_pool(self.pool, None);
            self.device.destroy_descriptor_set_layout(self.layout, None);
        }
    }
}

unsafe fn create_staging(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    device: &ash::Device,
    bytes: &[u8],
) -> Result<(vk::Buffer, vk::DeviceMemory), String> {
    let buffer = device
        .create_buffer(
            &vk::BufferCreateInfo::default()
                .size(bytes.len() as u64)
                .usage(vk::BufferUsageFlags::TRANSFER_SRC | vk::BufferUsageFlags::UNIFORM_BUFFER)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )
        .map_err(|e| format!("XR texture staging: {e:?}"))?;
    let requirements = device.get_buffer_memory_requirements(buffer);
    let index = memory_type(
        instance,
        physical,
        requirements.memory_type_bits,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    )?;
    let memory = device
        .allocate_memory(
            &vk::MemoryAllocateInfo::default()
                .allocation_size(requirements.size)
                .memory_type_index(index),
            None,
        )
        .map_err(|e| format!("XR texture staging memory: {e:?}"))?;
    device
        .bind_buffer_memory(buffer, memory, 0)
        .map_err(|e| format!("XR texture staging bind: {e:?}"))?;
    let ptr = device
        .map_memory(memory, 0, bytes.len() as u64, vk::MemoryMapFlags::empty())
        .map_err(|e| format!("XR texture staging map: {e:?}"))?;
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast(), bytes.len());
    device.unmap_memory(memory);
    Ok((buffer, memory))
}

unsafe fn memory_type(
    instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    allowed: u32,
    flags: vk::MemoryPropertyFlags,
) -> Result<u32, String> {
    let props = instance.get_physical_device_memory_properties(physical);
    (0..props.memory_type_count)
        .find(|&index| {
            allowed & (1 << index) != 0
                && props.memory_types[index as usize]
                    .property_flags
                    .contains(flags)
        })
        .ok_or_else(|| format!("XR texture memory type for {flags:?} unavailable"))
}
