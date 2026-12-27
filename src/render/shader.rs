use ash::vk;
use std::fs;
use std::path::Path;

pub struct ShaderManager;

impl ShaderManager {
    pub fn load_shader(path: &str) -> Vec<u32> {
        let exe = std::env::current_exe().ok();
        let bundled = exe.as_deref().and_then(Path::parent).map(|dir| dir.join(path));
        let bytes = bundled.as_ref().and_then(|path| fs::read(path).ok())
            .or_else(|| fs::read(path).ok())
            .unwrap_or_else(|| panic!("Shader not found: {path}"));

        // Конвертируем байты в SPIR-V (u32)
        let code = bytes.chunks_exact(4)
            .map(|c| u32::from_le_bytes(c.try_into().unwrap()))
            .collect::<Vec<_>>();
        
        code
    }

    pub fn create_shader_module(device: &ash::Device, code: &[u32]) -> vk::ShaderModule {
        unsafe {
            device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(code), None)
                .expect("Failed to create shader module")
        }
    }
}