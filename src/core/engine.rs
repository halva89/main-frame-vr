use crate::animation::Animator;
use crate::core::scene::Scene;
use crate::math::Vec3;
use crate::physics::PhysicsWorld;
use crate::platform::CustomWindow;
use crate::render::Renderer;
use crate::scene_parser::bind::{BindAction, BindCommand};
use crate::scene_parser::{
    self, Dependencies, FileStamp, RenderMode, SceneError, SceneObject, SceneSettings,
};
use rapier3d::na::vector;
use rapier3d::prelude::{ColliderBuilder, Point, Rotation};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};

const RELOAD_POLL_INTERVAL: Duration = Duration::from_millis(100);
const RELOAD_SETTLE_TIME: Duration = Duration::from_millis(150);

pub struct Engine {
    settings: SceneSettings,
    scene: Scene,
    window: Option<CustomWindow>,
    renderer: Option<Renderer>,
    animator: Animator,
    physics: Option<PhysicsWorld>,
    scene_path: PathBuf,
    observed_files: Dependencies,
    next_reload_check: Instant,
    reload_after: Option<Instant>,
    camera_pos: Vec3,
    camera_target: Vec3,
    yaw: f32,
    pitch: f32,
    camera_active: bool,
    #[allow(dead_code)]
    dragging: bool,
    #[allow(dead_code)]
    drag_ox: f32,
    #[allow(dead_code)]
    drag_oy: f32,
    #[allow(dead_code)]
    drag_wx: i32,
    #[allow(dead_code)]
    drag_wy: i32,
    #[allow(dead_code)]
    prev_mouse_down: bool,
}

impl Engine {
    pub fn run_from(path: impl Into<PathBuf>) -> Result<(), SceneError> {
        let path = path.into();
        let mut dependencies = Dependencies::new();
        let (settings, objects) =
            scene_parser::load_scene_with_dependencies(&path, &mut dependencies)?;
        println!(
            "[Engine] Loaded {} objects, {} binds",
            objects.len(),
            settings.binds.len()
        );
        let mut engine = Engine::new_with_path(settings, path);
        engine.observed_files = dependencies;
        engine.add_objects(objects);
        engine.run();
        Ok(())
    }

    pub fn new(settings: SceneSettings) -> Self {
        Self::new_with_path(settings, PathBuf::new())
    }

    pub fn new_with_path(settings: SceneSettings, scene_path: impl Into<PathBuf>) -> Self {
        let camera_active = settings.camera_enabled;
        let mut engine = Self {
            settings,
            scene: Scene::new(),
            window: None,
            renderer: None,
            animator: Animator::new(),
            physics: Some(PhysicsWorld::new()),
            scene_path: scene_path.into(),
            observed_files: Dependencies::new(),
            next_reload_check: Instant::now(),
            reload_after: None,
            camera_pos: Vec3::new(0.0, 0.0, 5.0),
            camera_target: Vec3::new(0.0, 0.0, 0.0),
            yaw: -90.0_f32.to_radians(),
            pitch: 0.0,
            camera_active,
            dragging: false,
            drag_ox: 0.0,
            drag_oy: 0.0,
            drag_wx: 0,
            drag_wy: 0,
            prev_mouse_down: false,
        };
        // Стартовая камера из настроек сцены: строим yaw/pitch так, чтобы камера
        // смотрела из camera_pos на camera_target (по умолчанию совпадает с
        // прежним поведением — спереди на центр).
        {
            let (px, py, pz) = engine.settings.camera_pos;
            let (tx, ty, tz) = engine.settings.camera_target;
            engine.camera_pos = Vec3::new(px, py, pz);
            engine.camera_target = Vec3::new(tx, ty, tz);
            let (dx, dy, dz) = (tx - px, ty - py, tz - pz);
            let horiz = (dx * dx + dz * dz).sqrt();
            engine.pitch = if horiz > 1e-6 {
                dy.atan2(horiz)
            } else if dy >= 0.0 {
                std::f32::consts::FRAC_PI_2
            } else {
                -std::f32::consts::FRAC_PI_2
            };
            engine.yaw = dz.atan2(dx);
        }
        engine
    }

    fn reload_scene(&mut self) -> bool {
        let mut dependencies = Dependencies::new();
        match scene_parser::load_scene_with_dependencies(&self.scene_path, &mut dependencies) {
            Ok((settings, objects)) => {
                self.settings = settings;
                self.camera_active = self.settings.camera_enabled;
                self.scene = Scene::new();
                self.animator = Animator::new();
                self.physics = Some(PhysicsWorld::new());
                self.add_objects(objects);
                self.observed_files = dependencies;
                println!(
                    "[Engine] Reloaded {} ({} objects)",
                    self.scene_path.display(),
                    self.scene.len()
                );
                true
            }
            Err(error) => {
                // Keep watching paths encountered by the failed load so fixing only a dependency retries it.
                self.observed_files.extend(dependencies);
                eprintln!("[Engine] Keeping the last valid scene: {error}");
                false
            }
        }
    }

    fn check_reload(&mut self, now: Instant) -> bool {
        if self.scene_path == Path::new("") || now < self.next_reload_check {
            return false;
        }
        self.next_reload_check = now + RELOAD_POLL_INTERVAL;
        let mut changed = false;
        for (path, previous) in &mut self.observed_files {
            let current = FileStamp::read(path);
            if *previous != current {
                *previous = current;
                changed = true;
            }
        }
        if changed {
            self.reload_after = Some(now + RELOAD_SETTLE_TIME);
        }
        if self.reload_after.is_some_and(|deadline| now >= deadline) {
            self.reload_after = None;
            return self.reload_scene();
        }
        false
    }

    pub fn add_objects(&mut self, objects: Vec<SceneObject>) {
        let first_new = self.scene.len();
        for obj in objects.into_iter() {
            if let SceneObject::Animated(anim, _) = &obj {
                self.animator
                    .add_animation(&anim.name, anim.keyframes.clone());
            }
            self.scene.add_object(obj);
        }

        if let Some(physics) = self.physics.as_mut() {
            for obj in self.scene.get_objects_mut().iter_mut().skip(first_new) {
                if let Some(props) = obj.physics.as_ref() {
                    let (px, py, pz) = obj.transform.position;
                    let (rx, ry, rz) = obj.transform.rotation;
                    let (sx, sy, sz) = obj.transform.scale;
                    let (min, max) = (obj.aabb_min, obj.aabb_max);
                    let half = vector![
                        ((max.x - min.x) * 0.5 * sx.abs()).max(0.01),
                        ((max.y - min.y) * 0.5 * sy.abs()).max(0.01),
                        ((max.z - min.z) * 0.5 * sz.abs()).max(0.01),
                    ];
                    let box_collider = || {
                        ColliderBuilder::cuboid(half.x, half.y, half.z).translation(vector![
                            (max.x + min.x) * 0.5 * sx,
                            (max.y + min.y) * 0.5 * sy,
                            (max.z + min.z) * 0.5 * sz,
                        ])
                    };
                    let collider = match obj.mesh.sphere_radius {
                        Some(radius) if sx.abs() == sy.abs() && sx.abs() == sz.abs() => {
                            ColliderBuilder::ball((radius * sx.abs()).max(0.01))
                        }
                        Some(radius) => {
                            // Use a modest convex approximation for ellipsoids, independent of render detail.
                            let geometry = crate::render::mesh::Mesh::sphere(radius, 16);
                            let points: Vec<_> = geometry
                                .vertices
                                .chunks_exact(3)
                                .map(|v| Point::new(v[0] * sx, v[1] * sy, v[2] * sz))
                                .collect();
                            ColliderBuilder::convex_hull(&points).unwrap_or_else(box_collider)
                        }
                        None => box_collider(),
                    };
                    obj.physics_handle = Some(physics.add_body_with_collider(
                        vector![px, py, pz],
                        Rotation::from_euler_angles(rx, ry, rz),
                        collider,
                        props.mass,
                        props.restitution,
                    ));
                }
            }
        }
    }

    fn apply_bind_command(&mut self, command: BindCommand) {
        match command {
            BindCommand::Wireframe(value) => {
                self.settings.wireframe = value.apply(self.settings.wireframe);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_wireframe(self.settings.wireframe);
                }
            }
            BindCommand::Thermal(value) => {
                self.settings.thermal = value.apply(self.settings.thermal);
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_thermal(self.settings.thermal);
                }
            }
            BindCommand::Camera(value) => {
                self.camera_active = value.apply(self.camera_active);
                self.settings.camera_enabled = self.camera_active;
            }
            BindCommand::Background(color) => {
                self.settings.background = color;
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.set_background(color);
                }
            }
        }
    }

    fn execute_binds(&mut self, key: KeyCode) {
        let binds: Vec<_> = self
            .settings
            .binds
            .iter()
            .filter(|bind| bind.key == key)
            .cloned()
            .collect();
        for bind in binds {
            let mut dependencies = Dependencies::new();
            let result =
                scene_parser::evaluate_bind(&bind, self.settings.random_enabled, &mut dependencies);
            // Do not hide pending changes by replacing the stamps tracked by the current scene.
            for (path, stamp) in dependencies {
                self.observed_files.entry(path).or_insert(stamp);
            }
            match result {
                Ok(program) => {
                    let before = self.scene.len();
                    let mut objects = Vec::new();
                    for action in program {
                        match action {
                            BindAction::Object(object) => objects.push(object),
                            BindAction::Command(command) => {
                                self.add_objects(std::mem::take(&mut objects));
                                self.apply_bind_command(command);
                            }
                        }
                    }
                    self.add_objects(objects);
                    log::debug!("Bind {key:?} added {} objects", self.scene.len() - before);
                }
                Err(error) => eprintln!("[Bind] {error}"),
            }
        }
    }

    pub fn run(&mut self) {
        println!("[Engine] Starting event loop");
        let event_loop = EventLoop::new().unwrap();
        let _ = event_loop.run_app(self);
    }

    fn render_frame(&mut self) {
        let Some(mut window) = self.window.take() else {
            return;
        };
        let Some(mut renderer) = self.renderer.take() else {
            self.window = Some(window);
            return;
        };

        if self.check_reload(Instant::now()) {
            renderer.reload_scene(&self.settings);
        }

        window.time.update();
        let speed = 5.0 * window.time.delta();

        if self.camera_active {
            if window
                .input
                .mouse_buttons
                .contains(&winit::event::MouseButton::Right)
            {
                let dx = window.input.mouse_delta_x;
                let dy = window.input.mouse_delta_y;
                self.yaw += dx * 0.002;
                self.pitch -= dy * 0.002;
                self.pitch = self.pitch.clamp(-1.5, 1.5);
            }

            let front = Vec3::new(
                self.yaw.cos() * self.pitch.cos(),
                self.pitch.sin(),
                self.yaw.sin() * self.pitch.cos(),
            )
            .normalize();
            self.camera_target = self.camera_pos + front;

            let forward = front;
            let right = forward.cross(&Vec3::new(0.0, 1.0, 0.0)).normalize();

            if window.input.is_key_pressed(KeyCode::KeyW) {
                self.camera_pos = self.camera_pos + forward * speed;
            }
            if window.input.is_key_pressed(KeyCode::KeyS) {
                self.camera_pos = self.camera_pos - forward * speed;
            }
            if window.input.is_key_pressed(KeyCode::KeyA) {
                self.camera_pos = self.camera_pos - right * speed;
            }
            if window.input.is_key_pressed(KeyCode::KeyD) {
                self.camera_pos = self.camera_pos + right * speed;
            }
            if window.input.is_key_pressed(KeyCode::KeyQ) {
                self.camera_pos.y += speed;
            }
            if window.input.is_key_pressed(KeyCode::KeyE) {
                self.camera_pos.y -= speed;
            }
            self.camera_target = self.camera_pos + front;
            renderer.set_camera(self.camera_pos, self.camera_target);
        }

        let dt = window.time.delta();
        self.animator.advance(dt);

        for object in self.scene.get_objects_mut() {
            if object.is_animated {
                let an = object.anim_name.clone();
                self.animator.apply(&mut object.transform, &an);
                if let Some(c) = self.animator.get_current_color(&an) {
                    object.color = c;
                }
            }
        }

        if let Some(physics) = self.physics.as_mut() {
            physics.advance(f64::from(dt));
            for object in self.scene.get_objects_mut() {
                if let Some(handle) = object.physics_handle {
                    if let Some(body) = physics.bodies.get(handle) {
                        let pos = body.translation();
                        let (rx, ry, rz) = body.rotation().euler_angles();
                        object.transform.set_position(pos.x, pos.y, pos.z);
                        object.transform.set_rotation(rx, ry, rz);
                    }
                }
            }
        }

        let ui_layout = crate::render::ui::layout(window.width as f32, window.height as f32);
        let (nx, ny) = crate::render::ui::mouse_to_ndc(
            window.width as f32,
            window.height as f32,
            window.input.mouse_x,
            window.input.mouse_y,
        );
        let hover = match crate::render::ui::hit_test(&ui_layout, nx, ny) {
            crate::render::ui::UiHit::Close => 2,
            crate::render::ui::UiHit::Minimize => 1,
            _ => 0,
        };
        renderer.render(&self.scene, window.width, window.height, hover, dt);
        window.input.reset_delta();

        self.renderer = Some(renderer);
        self.window = Some(window);
    }
}

impl ApplicationHandler for Engine {
    fn resumed(&mut self, elwt: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let mut window = CustomWindow::new(&self.settings);
        window.init_window(elwt);
        let mut renderer = Renderer::new(
            &window,
            self.settings.render_mode == RenderMode::Heavy,
            self.settings.aa_type,
            self.settings.thermal,
        );
        renderer.set_background(self.settings.background);
        renderer.set_wireframe(self.settings.wireframe);
        renderer.set_camera(self.camera_pos, self.camera_target);
        window.time.last_frame_time = Instant::now();

        println!("[Engine] Window + Vulkan ready");
        self.window = Some(window);
        self.renderer = Some(renderer);
    }

    fn window_event(
        &mut self,
        elwt: &ActiveEventLoop,
        _: winit::window::WindowId,
        event: WindowEvent,
    ) {
        match event {
            WindowEvent::CloseRequested => elwt.exit(),
            WindowEvent::RedrawRequested => self.render_frame(),
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(window) = self.window.as_mut() {
                    window.handle_event(&event);
                }
                // Собственная панель окна: кнопки закрытия/сворачивания и перетаскивание.
                if state == ElementState::Pressed && button == MouseButton::Left {
                    if let Some(window) = self.window.as_ref() {
                        let l =
                            crate::render::ui::layout(window.width as f32, window.height as f32);
                        let (nx, ny) = crate::render::ui::mouse_to_ndc(
                            window.width as f32,
                            window.height as f32,
                            window.input.mouse_x,
                            window.input.mouse_y,
                        );
                        match crate::render::ui::hit_test(&l, nx, ny) {
                            crate::render::ui::UiHit::Close => elwt.exit(),
                            crate::render::ui::UiHit::Minimize => {
                                if let Some(raw) = window.raw.as_ref() {
                                    raw.set_minimized(true);
                                }
                            }
                            crate::render::ui::UiHit::Panel => {
                                if let Some(raw) = window.raw.as_ref() {
                                    let _ = raw.drag_window();
                                }
                            }
                            crate::render::ui::UiHit::None => {}
                        }
                    }
                }
            }
            _ => {
                if let Some(window) = self.window.as_mut() {
                    window.handle_event(&event);
                }
                if let WindowEvent::KeyboardInput {
                    event:
                        KeyEvent {
                            physical_key: PhysicalKey::Code(key),
                            state: ElementState::Pressed,
                            repeat: false,
                            ..
                        },
                    ..
                } = event
                {
                    self.execute_binds(key);
                }
            }
        }
    }

    fn about_to_wait(&mut self, _: &ActiveEventLoop) {
        // Непрерывный рендер: просим следующий кадр у окна. Сама отрисовка
        // происходит в WindowEvent::RedrawRequested, темп задаёт композитор
        // (present-mode FIFO синхронизирован с вертикальной развёрткой).
        if let Some(window) = self.window.as_ref() {
            if let Some(raw) = window.raw.as_ref() {
                raw.request_redraw();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Color;

    #[test]
    fn bind_runs_commands_and_adds_objects_once_per_dispatch() {
        let source = "bind\nkey F2\nwireframe toggle\nthermal on\nbackground 0.1 0.2 0.3\nposition 2 3 4\ncube\n1\n1 0 0\n.bind\n";
        let (settings, objects) = scene_parser::parse_scene_text(source).unwrap();
        let mut engine = Engine::new(settings);
        engine.add_objects(objects);
        assert_eq!(engine.scene.len(), 0);
        engine.execute_binds(KeyCode::F2);
        assert!(engine.settings.wireframe);
        assert!(engine.settings.thermal);
        assert_eq!(engine.settings.background, Color::new(0.1, 0.2, 0.3));
        assert_eq!(engine.scene.len(), 1);
        assert_eq!(
            engine.scene.get_objects()[0].transform.position,
            (2.0, 3.0, 4.0)
        );
        engine.execute_binds(KeyCode::F2);
        assert!(!engine.settings.wireframe);
        assert_eq!(engine.scene.len(), 2);
    }

    #[test]
    fn adding_bind_objects_does_not_duplicate_existing_physics_bodies() {
        let source =
            "physics: m=1\ncube\n1\n1 1 1\nbind\nkey F3\nphysics: m=1\ncube\n1\n0 1 0\n.bind\n";
        let (settings, objects) = scene_parser::parse_scene_text(source).unwrap();
        let mut engine = Engine::new(settings);
        engine.add_objects(objects);
        let initial_count = engine.physics.as_ref().unwrap().bodies.len();
        engine.execute_binds(KeyCode::F3);
        assert_eq!(
            engine.physics.as_ref().unwrap().bodies.len(),
            initial_count + 1
        );
    }

    #[test]
    fn random_addon_is_available_in_bind_body() {
        let source = "use random.lib\nbind\nkey SPACE\npos randnum(5, 10) 2 choice(-2, 2)\nsphere\n0.5\n16\n1 0 0\n.bind\n";
        let (settings, objects) = scene_parser::parse_scene_text(source).unwrap();
        let mut engine = Engine::new(settings);
        engine.add_objects(objects);
        engine.execute_binds(KeyCode::Space);
        assert_eq!(engine.scene.len(), 1);
        let position = engine.scene.get_objects()[0].transform.position;
        assert!((5.0..=10.0).contains(&position.0));
        assert!(position.2 == -2.0 || position.2 == 2.0);
    }

    #[test]
    fn showcase_space_spawns_sphere_within_floor() {
        let scene = format!("{}/assets/main.mff", env!("CARGO_MANIFEST_DIR"));
        let (settings, objects) = scene_parser::load_scene(&scene).unwrap();
        let mut engine = Engine::new_with_path(settings, scene);
        engine.add_objects(objects);
        let initial_count = engine.scene.len();
        engine.execute_binds(KeyCode::Space);
        assert_eq!(engine.scene.len(), initial_count + 1);
        let position = engine.scene.get_objects()[initial_count].transform.position;
        assert!((-9.0..=9.0).contains(&position.0));
        assert_eq!(position.1, 6.0);
        assert!((-7.0..=7.0).contains(&position.2));
        let handle = engine.scene.get_objects()[initial_count]
            .physics_handle
            .unwrap();
        let world = engine.physics.as_ref().unwrap();
        let body = &world.bodies[handle];
        assert!(world.colliders[body.colliders()[0]]
            .shape()
            .as_ball()
            .is_some());
    }
    #[test]
    fn reload_keeps_previous_scene_and_recovers_when_missing_dependency_appears() {
        let directory =
            std::env::temp_dir().join(format!("mainframe_reload_{}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        let root = directory.join("main.mff");
        std::fs::write(&root, "cube\n1\n").unwrap();
        let mut dependencies = Dependencies::new();
        let (settings, objects) =
            scene_parser::load_scene_with_dependencies(&root, &mut dependencies).unwrap();
        let mut engine = Engine::new_with_path(settings, root.clone());
        engine.observed_files = dependencies;
        engine.add_objects(objects);
        let now = Instant::now();

        std::fs::write(&root, "thermal true\nuse child.mff\n").unwrap();
        assert!(!engine.check_reload(now));
        assert!(!engine.check_reload(now + Duration::from_millis(300)));
        assert_eq!(engine.scene.len(), 1);
        assert!(!engine.settings.thermal);

        std::fs::write(directory.join("child.mff"), "cube\n2\ncube\n3\n").unwrap();
        assert!(!engine.check_reload(now + Duration::from_millis(450)));
        assert!(engine.check_reload(now + Duration::from_millis(750)));
        assert_eq!(engine.scene.len(), 2);
        assert!(engine.settings.thermal);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
