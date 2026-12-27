use rapier3d::na::vector;
use rapier3d::prelude::*;

const STEP_SECONDS: f64 = 1.0 / 60.0;
const MAX_FRAME_SECONDS: f64 = 0.25;

pub struct PhysicsWorld {
    pub gravity: Vector<f32>,
    pub integration_parameters: IntegrationParameters,
    pub physics_pipeline: PhysicsPipeline,
    pub island_manager: IslandManager,
    pub broad_phase: BroadPhase,
    pub narrow_phase: NarrowPhase,
    pub bodies: RigidBodySet,
    pub colliders: ColliderSet,
    pub impulse_joints: ImpulseJointSet,
    pub multibody_joints: MultibodyJointSet,
    pub ccd_solver: CCDSolver,
    accumulated_seconds: f64,
}

impl PhysicsWorld {
    pub fn new() -> Self {
        let mut world = Self {
            gravity: vector![0.0, -9.81, 0.0],
            integration_parameters: IntegrationParameters {
                dt: STEP_SECONDS as f32,
                ..IntegrationParameters::default()
            },
            physics_pipeline: PhysicsPipeline::new(),
            island_manager: IslandManager::new(),
            broad_phase: BroadPhase::new(),
            narrow_phase: NarrowPhase::new(),
            bodies: RigidBodySet::new(),
            colliders: ColliderSet::new(),
            impulse_joints: ImpulseJointSet::new(),
            multibody_joints: MultibodyJointSet::new(),
            ccd_solver: CCDSolver::new(),
            accumulated_seconds: 0.0,
        };
        // Неявный пол мира: горизонтальная полуплоскость на y = 0. Сцены рисуют
        // визуальный пол без physics-свойств, поэтому без этого тела падают вниз.
        let ground = RigidBodyBuilder::fixed().build();
        let gh = world.bodies.insert(ground);
        let halfspace = ColliderBuilder::halfspace(Vector::y_axis()).build();
        world
            .colliders
            .insert_with_parent(halfspace, gh, &mut world.bodies);
        world
    }

    pub fn add_body(
        &mut self,
        pos: Vector<f32>,
        half: Vector<f32>,
        mass: f32,
        restitution: f32,
    ) -> RigidBodyHandle {
        let collider = ColliderBuilder::cuboid(half.x, half.y, half.z);
        self.add_body_with_collider(pos, Rotation::identity(), collider, mass, restitution)
    }

    pub(crate) fn add_body_with_collider(
        &mut self,
        pos: Vector<f32>,
        rotation: Rotation<f32>,
        collider: ColliderBuilder,
        mass: f32,
        restitution: f32,
    ) -> RigidBodyHandle {
        let builder = if mass <= 0.0 {
            RigidBodyBuilder::fixed()
        } else {
            RigidBodyBuilder::dynamic().ccd_enabled(true)
        };
        let body = builder
            .position(Isometry::from_parts(pos.into(), rotation))
            .build();
        let handle = self.bodies.insert(body);
        let collider = collider.restitution(restitution);
        let collider = if mass > 0.0 {
            collider.mass(mass)
        } else {
            collider
        };
        self.colliders
            .insert_with_parent(collider.build(), handle, &mut self.bodies);
        handle
    }

    pub fn advance(&mut self, frame_seconds: f64) {
        if !frame_seconds.is_finite() || frame_seconds <= 0.0 {
            return;
        }
        // Bound catch-up work after stalls, then carry forward the fractional step.
        self.accumulated_seconds += frame_seconds.min(MAX_FRAME_SECONDS);
        while self.accumulated_seconds + 1e-10 >= STEP_SECONDS {
            self.step();
            self.accumulated_seconds = (self.accumulated_seconds - STEP_SECONDS).max(0.0);
        }
    }

    pub fn step(&mut self) {
        self.physics_pipeline.step(
            &self.gravity,
            &self.integration_parameters,
            &mut self.island_manager,
            &mut self.broad_phase,
            &mut self.narrow_phase,
            &mut self.bodies,
            &mut self.colliders,
            &mut self.impulse_joints,
            &mut self.multibody_joints,
            &mut self.ccd_solver,
            None,
            &(),
            &(),
        );
    }

    pub fn get_body_pos(&self, handle: RigidBodyHandle) -> Vector<f32> {
        *self.bodies.get(handle).unwrap().translation()
    }
}

impl Default for PhysicsWorld {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_fall_at_30_60_and_120_fps() {
        let trajectory = |fps| {
            let mut world = PhysicsWorld::new();
            let body = world.add_body_with_collider(
                vector![0.0, 10.0, 0.0],
                Rotation::identity(),
                ColliderBuilder::ball(0.5),
                1.0,
                0.0,
            );
            let frame_seconds = f64::from(1.0_f32 / fps as f32);
            let mut heights = Vec::new();
            for _ in 0..4 {
                for _ in 0..(fps / 2) {
                    world.advance(frame_seconds);
                }
                heights.push(world.get_body_pos(body).y);
            }
            heights
        };
        let reference = trajectory(60);
        assert!(reference[0] < 9.0 && reference[0] > 8.5);
        for fps in [30, 120] {
            for (height, expected) in trajectory(fps).into_iter().zip(&reference) {
                assert!(
                    (height - expected).abs() < 1e-4,
                    "{fps} FPS: {height} versus {expected}"
                );
            }
        }
        assert!(
            (reference[3] - 0.5).abs() < 0.02,
            "sphere rests on floor: {:?}",
            reference
        );
    }

    #[test]
    fn falling_body_stays_above_ground() {
        let mut world = PhysicsWorld::new();
        let body = world.add_body(vector![0.0, 6.0, 0.0], vector![0.45, 0.45, 0.45], 1.0, 0.65);

        for _ in 0..600 {
            world.step();
        }

        let height = world.get_body_pos(body).y;
        assert!(
            height >= 0.4 && height < 1.0,
            "body fell through ground: y={height}"
        );
    }
}
