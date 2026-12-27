use super::{camera, renderer::XrRenderer, with_graphics};
use crate::core::scene::Scene;
use crate::math::{Mat4, Vec3};
use crate::scene_parser;
use ash::vk::{self, Handle};
use openxr as xr;
use std::path::Path;
use std::time::Duration;

/// Runs a `.mff` scene as a stereoscopic OpenXR application.
pub fn run_scene(path: &Path, max_frames: Option<u64>) -> Result<(), String> {
    let (settings, objects) =
        scene_parser::load_scene(path).map_err(|error| format!("{}: {error}", path.display()))?;
    let mut scene = Scene::new();
    for object in objects {
        scene.add_object(object);
    }
    println!("[XR] Loaded {} scene objects", scene.len());
    let (px, py, pz) = settings.camera_pos;
    let (tx, ty, tz) = settings.camera_target;
    let eye = Vec3::new(px, py, pz);
    let target = Vec3::new(tx, ty, tz);
    let base_view = Mat4::look_at(eye, target, Vec3::new(0.0, 1.0, 0.0));
    let background = settings.background.as_array();
    with_graphics(
        move |xr_instance, system, vk_instance, physical, device, queue_family| unsafe {
            run_with_graphics(
                xr_instance,
                system,
                vk_instance,
                physical,
                device,
                queue_family,
                &scene,
                &base_view,
                background,
                max_frames,
            )
        },
    )
}

#[allow(clippy::too_many_arguments)]
unsafe fn run_with_graphics(
    xr_instance: &xr::Instance,
    system: xr::SystemId,
    vk_instance: &ash::Instance,
    physical: vk::PhysicalDevice,
    device: &ash::Device,
    queue_family: u32,
    scene: &Scene,
    base_view: &Mat4,
    background: [f32; 3],
    max_frames: Option<u64>,
) -> Result<(), String> {
    let (session, mut frame_waiter, mut frame_stream) = xr_instance
        .create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: vk_instance.handle().as_raw() as _,
                physical_device: physical.as_raw() as _,
                device: device.handle().as_raw() as _,
                queue_family_index: queue_family,
                queue_index: 0,
            },
        )
        .map_err(|error| format!("XR session: {error:?}"))?;
    let space = session
        .create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
        .or_else(|_| {
            session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY)
        })
        .map_err(|error| format!("XR reference space: {error:?}"))?;
    let blend_modes = xr_instance
        .enumerate_environment_blend_modes(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(|error| format!("XR blend modes: {error:?}"))?;
    let blend_mode = blend_modes
        .iter()
        .copied()
        .find(|&mode| mode == xr::EnvironmentBlendMode::OPAQUE)
        .or_else(|| blend_modes.first().copied())
        .ok_or("XR runtime reports no blend mode")?;
    let system_name = xr_instance
        .system_properties(system)
        .map_err(|error| format!("XR system properties: {error:?}"))?
        .system_name;
    let phone_tracking = system_name.contains("Phone HMD");
    if phone_tracking {
        println!("[XR] Phone tracking smoothing enabled");
    }
    let views = xr_instance
        .enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .map_err(|error| format!("XR stereo views: {error:?}"))?;
    if views.len() != 2 {
        return Err(format!("expected two XR views, got {}", views.len()));
    }
    let width = views
        .iter()
        .map(|view| view.recommended_image_rect_width)
        .max()
        .unwrap();
    let height = views
        .iter()
        .map(|view| view.recommended_image_rect_height)
        .max()
        .unwrap();
    let formats = session
        .enumerate_swapchain_formats()
        .map_err(|error| format!("XR swapchain formats: {error:?}"))?;
    let preferred = [
        vk::Format::R8G8B8A8_SRGB,
        vk::Format::B8G8R8A8_SRGB,
        vk::Format::R8G8B8A8_UNORM,
        vk::Format::B8G8R8A8_UNORM,
    ];
    let format = preferred
        .into_iter()
        .find(|candidate| formats.contains(&(candidate.as_raw() as u32)))
        .ok_or("XR runtime has no supported RGBA swapchain format")?;
    let mut swapchain = session
        .create_swapchain(&xr::SwapchainCreateInfo {
            create_flags: xr::SwapchainCreateFlags::EMPTY,
            usage_flags: xr::SwapchainUsageFlags::COLOR_ATTACHMENT
                | xr::SwapchainUsageFlags::SAMPLED,
            format: format.as_raw() as u32,
            sample_count: 1,
            width,
            height,
            face_count: 1,
            array_size: 2,
            mip_count: 1,
        })
        .map_err(|error| format!("XR swapchain: {error:?}"))?;
    let images = swapchain
        .enumerate_images()
        .map_err(|error| format!("XR swapchain images: {error:?}"))?;
    if images.is_empty() {
        return Err("XR swapchain has no images".into());
    }
    let mut renderer = XrRenderer::new(
        vk_instance,
        physical,
        device,
        queue_family,
        &images,
        format,
        width,
        height,
        scene,
    )?;
    println!(
        "[XR] Stereo swapchain: {width}x{height}, {} images, {} objects",
        images.len(),
        scene.len()
    );

    let mut event_storage = xr::EventDataBuffer::new();
    let mut session_running = false;
    let mut rendered_frames = 0_u64;
    let mut origin_pose: Option<Mat4> = None;
    let mut filtered_head: Option<xr::Posef> = None;
    'main: loop {
        while let Some(event) = xr_instance
            .poll_event(&mut event_storage)
            .map_err(|error| format!("XR event: {error:?}"))?
        {
            match event {
                xr::Event::SessionStateChanged(changed) => match changed.state() {
                    xr::SessionState::READY => {
                        session
                            .begin(xr::ViewConfigurationType::PRIMARY_STEREO)
                            .map_err(|error| format!("XR begin session: {error:?}"))?;
                        session_running = true;
                        println!("[XR] Session running");
                    }
                    xr::SessionState::STOPPING => {
                        session
                            .end()
                            .map_err(|error| format!("XR end session: {error:?}"))?;
                        session_running = false;
                    }
                    xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => break 'main,
                    _ => {}
                },
                xr::Event::InstanceLossPending(_) => break 'main,
                _ => {}
            }
        }
        if !session_running {
            std::thread::sleep(Duration::from_millis(10));
            continue;
        }
        let frame = frame_waiter
            .wait()
            .map_err(|error| format!("XR frame wait: {error:?}"))?;
        frame_stream
            .begin()
            .map_err(|error| format!("XR frame begin: {error:?}"))?;
        if !frame.should_render {
            frame_stream
                .end(frame.predicted_display_time, blend_mode, &[])
                .map_err(|error| format!("XR empty frame: {error:?}"))?;
            continue;
        }
        let (view_flags, located) = session
            .locate_views(
                xr::ViewConfigurationType::PRIMARY_STEREO,
                frame.predicted_display_time,
                &space,
            )
            .map_err(|error| format!("XR locate views: {error:?}"))?;
        if located.len() != 2 || !view_flags.contains(xr::ViewStateFlags::ORIENTATION_VALID) {
            frame_stream
                .end(frame.predicted_display_time, blend_mode, &[])
                .map_err(|error| format!("XR untracked frame: {error:?}"))?;
            continue;
        }
        let tracked_views = if phone_tracking {
            camera::smoothed_views(&located, &mut filtered_head, 0.35)
        } else {
            [located[0], located[1]]
        };
        let origin = origin_pose
            .get_or_insert_with(|| camera::pose_matrix(camera::head_pose(&tracked_views)));
        let image_index = swapchain
            .acquire_image()
            .map_err(|error| format!("XR acquire image: {error:?}"))?;
        swapchain
            .wait_image(xr::Duration::INFINITE)
            .map_err(|error| format!("XR wait image: {error:?}"))?;
        let render_result = renderer.render(
            image_index as usize,
            &tracked_views,
            origin,
            base_view,
            background,
        );
        let release_result = swapchain
            .release_image()
            .map_err(|error| format!("XR release image: {error:?}"));
        if let Err(error) = render_result {
            let _ = frame_stream.end(frame.predicted_display_time, blend_mode, &[]);
            return Err(error);
        }
        release_result?;
        let rect = xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di {
                width: width as i32,
                height: height as i32,
            },
        };
        let projection_views = [
            xr::CompositionLayerProjectionView::new()
                .pose(tracked_views[0].pose)
                .fov(tracked_views[0].fov)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&swapchain)
                        .image_array_index(0)
                        .image_rect(rect),
                ),
            xr::CompositionLayerProjectionView::new()
                .pose(tracked_views[1].pose)
                .fov(tracked_views[1].fov)
                .sub_image(
                    xr::SwapchainSubImage::new()
                        .swapchain(&swapchain)
                        .image_array_index(1)
                        .image_rect(rect),
                ),
        ];
        let layer = xr::CompositionLayerProjection::new()
            .space(&space)
            .views(&projection_views);
        frame_stream
            .end(frame.predicted_display_time, blend_mode, &[&layer])
            .map_err(|error| format!("XR frame end: {error:?}"))?;
        rendered_frames += 1;
        if max_frames.is_some_and(|max| rendered_frames >= max) {
            println!("[XR] Rendered {rendered_frames} stereo frames");
            break;
        }
    }
    device
        .device_wait_idle()
        .map_err(|error| format!("XR GPU shutdown: {error:?}"))?;
    Ok(())
}
