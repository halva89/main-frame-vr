//! OpenXR session setup shared by the diagnostic and VR scene renderer.

use ash::vk::{self, Handle};
use openxr as xr;

pub mod camera;
mod run;
mod renderer;
mod texture;
mod shadow;

pub use run::run_scene;

/// Checks the active OpenXR runtime, HMD, stereo configuration, Vulkan GPU,
/// and graphics session. Rendering into OpenXR swapchain images comes next.
pub fn probe() -> Result<(), String> {
    with_graphics(|xr_instance, system, vk_instance, physical, vk_device, queue_family| {
        let (session, _, _) = unsafe { xr_instance
            .create_session::<xr::Vulkan>(
                system,
                &xr::vulkan::SessionCreateInfo {
                    instance: vk_instance.handle().as_raw() as _,
                    physical_device: physical.as_raw() as _,
                    device: vk_device.handle().as_raw() as _,
                    queue_family_index: queue_family,
                    queue_index: 0,
                },
            ) }
            .map_err(|error| format!("cannot create OpenXR session: {error:?}"))?;
        let formats = session
            .enumerate_swapchain_formats()
            .map_err(|error| format!("cannot enumerate XR swapchain formats: {error:?}"))?;
        println!("OpenXR session ready; {} swapchain formats", formats.len());
        Ok(())
    })
}

fn with_graphics<F>(callback: F) -> Result<(), String>
where
    F: FnOnce(&xr::Instance, xr::SystemId, &ash::Instance, vk::PhysicalDevice, &ash::Device, u32) -> Result<(), String>,
{
    let entry = unsafe { xr::Entry::load(&()) }
        .map_err(|error| format!("cannot load OpenXR loader: {error}"))?;
    let available = entry
        .enumerate_extensions()
        .map_err(|error| format!("cannot enumerate extensions: {error:?}"))?;
    if !available.khr_vulkan_enable2 {
        return Err("active runtime does not support XR_KHR_vulkan_enable2".into());
    }

    let mut extensions = xr::ExtensionSet::default();
    extensions.khr_vulkan_enable2 = true;
    let xr_instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "main.frame vr",
                application_version: 1,
                engine_name: "main.frame",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &extensions,
            &[],
            &(),
        )
        .map_err(|error| format!("cannot create instance: {error:?}"))?;
    let properties = xr_instance
        .properties()
        .map_err(|error| format!("cannot read runtime properties: {error:?}"))?;
    println!("OpenXR runtime: {} {}", properties.runtime_name, properties.runtime_version);

    let system = xr_instance
        .system(xr::FormFactor::HEAD_MOUNTED_DISPLAY)
        .map_err(|error| format!("no active HMD: {error:?}"))?;
    let views = xr_instance
        .enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(|error| format!("stereo views unavailable: {error:?}"))?;
    if views.len() != 2 {
        return Err(format!("expected two stereo views, got {}", views.len()));
    }
    for (index, view) in views.iter().enumerate() {
        println!(
            "Eye {}: {}x{}, recommended samples {}",
            index,
            view.recommended_image_rect_width,
            view.recommended_image_rect_height,
            view.recommended_swapchain_sample_count
        );
    }

    let requirements = xr_instance
        .graphics_requirements::<xr::Vulkan>(system)
        .map_err(|error| format!("cannot read Vulkan requirements: {error:?}"))?;
    let api_version = xr::Version::new(1, 1, 0);
    if api_version < requirements.min_api_version_supported
        || api_version.major() > requirements.max_api_version_supported.major()
    {
        return Err(format!(
            "Vulkan 1.1 is outside runtime range {}..{}",
            requirements.min_api_version_supported,
            requirements.max_api_version_supported
        ));
    }

    // The OpenXR runtime must choose the Vulkan physical device. Choosing the
    // desktop renderer's preferred integrated/discrete GPU can select the wrong one.
    unsafe { with_vulkan(&xr_instance, system, callback) }
}

unsafe fn with_vulkan<F>(xr_instance: &xr::Instance, system: xr::SystemId, callback: F) -> Result<(), String>
where
    F: FnOnce(&xr::Instance, xr::SystemId, &ash::Instance, vk::PhysicalDevice, &ash::Device, u32) -> Result<(), String>,
{
    let vk_entry = ash::Entry::load().map_err(|error| format!("cannot load Vulkan: {error}"))?;
    let app_info = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
    let instance_info = vk::InstanceCreateInfo::default().application_info(&app_info);
    let raw_instance = xr_instance
        .create_vulkan_instance(
            system,
            std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
            &instance_info as *const _ as *const _,
        )
        .map_err(|error| format!("OpenXR Vulkan instance: {error:?}"))?
        .map_err(|code| format!("Vulkan instance creation: {:?}", vk::Result::from_raw(code)))?;
    let vk_instance = ash::Instance::load(
        vk_entry.static_fn(),
        vk::Instance::from_raw(raw_instance as _),
    );

    let result = with_device(xr_instance, system, &vk_entry, &vk_instance, callback);
    vk_instance.destroy_instance(None);
    result
}

unsafe fn with_device<F>(
    xr_instance: &xr::Instance,
    system: xr::SystemId,
    vk_entry: &ash::Entry,
    vk_instance: &ash::Instance,
    callback: F,
) -> Result<(), String>
where
    F: FnOnce(&xr::Instance, xr::SystemId, &ash::Instance, vk::PhysicalDevice, &ash::Device, u32) -> Result<(), String>,
{
    let physical = vk::PhysicalDevice::from_raw(
        xr_instance
            .vulkan_graphics_device(system, vk_instance.handle().as_raw() as _)
            .map_err(|error| format!("OpenXR GPU selection: {error:?}"))? as _,
    );
    let properties = vk_instance.get_physical_device_properties(physical);
    let gpu_name = std::ffi::CStr::from_ptr(properties.device_name.as_ptr()).to_string_lossy();
    println!("OpenXR Vulkan GPU: {gpu_name}");
    if properties.api_version < vk::API_VERSION_1_1 {
        return Err("runtime-selected GPU does not support Vulkan 1.1".into());
    }
    let queue_family = vk_instance
        .get_physical_device_queue_family_properties(physical)
        .iter()
        .position(|family| family.queue_flags.contains(vk::QueueFlags::GRAPHICS))
        .ok_or("runtime-selected GPU has no graphics queue")? as u32;
    let priorities = [1.0];
    let queue_info = [vk::DeviceQueueCreateInfo::default()
        .queue_family_index(queue_family)
        .queue_priorities(&priorities)];
    let device_info = vk::DeviceCreateInfo::default().queue_create_infos(&queue_info);
    let raw_device = xr_instance
        .create_vulkan_device(
            system,
            std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
            physical.as_raw() as _,
            &device_info as *const _ as *const _,
        )
        .map_err(|error| format!("OpenXR Vulkan device: {error:?}"))?
        .map_err(|code| format!("Vulkan device creation: {:?}", vk::Result::from_raw(code)))?;
    let vk_device = ash::Device::load(
        vk_instance.fp_v1_0(),
        vk::Device::from_raw(raw_device as _),
    );

    let result = callback(xr_instance, system, vk_instance, physical, &vk_device, queue_family);
    vk_device.destroy_device(None);
    result
}
