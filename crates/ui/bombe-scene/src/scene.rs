//! The room, the machine, the lights, the beam and the render pipeline.

use crate::colors::{rgb, Colors, Rgb};
use crate::dial::dial_texture;
use crate::geom::{face_disc, open_cone, tube};
use crate::light::{DirLight, KeyLight};
use crate::motion::{self, Pose};
use crate::post::{BloomPass, Composite, FogPass};
use three_d::*;

const TAU: f32 = std::f32::consts::TAU;

/// The scene's shading works on the colour values as plain numbers and applies gamma at the end.
/// three-d decodes a material's colour from sRGB first, so encode it here: the shader then gets
/// the original numbers back.
fn paint(rgb: Rgb) -> Srgba {
    let encode = |v: f32| {
        if v <= 0.0031308 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    };
    let [r, g, b] = rgb.map(encode);
    Srgba::from([r, g, b, 1.0])
}

fn vector([r, g, b]: Rgb) -> Vec3 {
    vec3(r, g, b)
}

/// Additive visible cone of light. Alpha = gain * h^2 * edge^1.6, where h is 1
/// at the lamp and 0 at the floor, and edge fades the silhouette of the cone.
pub struct BeamMaterial {
    pub apex: Vec3,
    pub axis: Vec3,
    pub height: f32,
    pub tint: Vec3,
    pub gain: f32,
}

impl Material for BeamMaterial {
    fn fragment_shader_source(&self, _l: &[&dyn Light]) -> String {
        "
        in vec3 pos;
        in vec3 nor;
        uniform vec3 camPos;
        uniform vec3 apex;
        uniform vec3 axisDir;
        uniform float beamHeight;
        uniform vec3 tint;
        uniform float gain;
        layout (location = 0) out vec4 outColor;
        void main() {
            float along = clamp(dot(pos - apex, axisDir) / beamHeight, 0.0, 1.0);
            float h = 1.0 - along;
            vec3 V = normalize(camPos - pos);
            float edge = abs(dot(normalize(nor), V));
            float a = gain * h * h * pow(edge, 1.6);
            outColor = vec4(tint * a, a);
        }"
        .to_string()
    }
    fn id(&self) -> EffectMaterialId {
        EffectMaterialId(0x2001)
    }
    fn use_uniforms(&self, program: &Program, viewer: &dyn Viewer, _l: &[&dyn Light]) {
        program.use_uniform("camPos", viewer.position());
        program.use_uniform("apex", self.apex);
        program.use_uniform("axisDir", self.axis);
        program.use_uniform("beamHeight", self.height);
        program.use_uniform("tint", self.tint);
        program.use_uniform("gain", self.gain);
    }
    fn render_states(&self) -> RenderStates {
        RenderStates {
            write_mask: WriteMask::COLOR,
            blend: Blend::ADD,
            cull: Cull::None,
            depth_test: DepthTest::LessOrEqual,
        }
    }
    fn material_type(&self) -> MaterialType {
        MaterialType::Transparent
    }
}

const KEY_INTENSITY: f32 = 4.2;
const RIM_INTENSITY: f32 = 0.7;
const FILL_INTENSITY: f32 = 0.1;
const AMBIENT_INTENSITY: f32 = 0.05;
const BEAM_GAIN: f32 = 0.2;
const BLOOM_STRENGTH: f32 = 0.6;
const BLOOM_THRESHOLD: f32 = 0.8;
const DOF_SCALE: f32 = 0.0009;
const DOF_MAX_PX: f32 = 7.2;

/// Turning speed of the three rows of a bank, in letters per second.
const ROW_SPEEDS: [f64; 3] = [26.0 / 2.6, 26.0 / 9.0, 1.0];

/// One drum's speed and the letter it starts at.
struct Drum {
    letters_per_s: f64,
    start: u8,
}

pub struct Scene {
    ctx: Context,
    camera: Camera,
    width: u32,
    height: u32,
    statics: Vec<Gm<Mesh, PhysicalMaterial>>,
    lamps: Vec<Gm<Mesh, PhysicalMaterial>>,
    drum_sides: Gm<InstancedMesh, PhysicalMaterial>,
    drum_faces: Gm<InstancedMesh, PhysicalMaterial>,
    drum_transforms: Vec<Mat4>,
    steps: Vec<u8>,
    beam: Gm<Mesh, BeamMaterial>,
    key: KeyLight,
    rim: DirLight,
    fill: DirLight,
    hemi: AmbientLight,
    targets: Targets,
    drums: Vec<Drum>,
    fog: Vec3,
}

/// Everything a frame is drawn into before the screen, all sized by the window.
struct Targets {
    hdr_color: Texture2D,
    hdr_depth: DepthTexture2D,
    fogged: Texture2D,
    ldr: Texture2D,
    half: [Texture2D; 2],
    quarter: [Texture2D; 2],
}

impl Targets {
    fn new(ctx: &Context, width: u32, height: u32) -> Self {
        let edge = Wrapping::ClampToEdge;
        let linear = Interpolation::Linear;
        let pair = |part: u32| [0, 1].map(|_| hdr_tex(ctx, width / part, height / part));
        Self {
            hdr_color: hdr_tex(ctx, width, height),
            hdr_depth: DepthTexture2D::new::<f32>(ctx, width, height, edge, edge),
            fogged: hdr_tex(ctx, width, height),
            ldr: Texture2D::new_empty::<[u8; 4]>(
                ctx, width, height, linear, linear, None, edge, edge,
            ),
            half: pair(2),
            quarter: pair(4),
        }
    }
}

fn hdr_tex(ctx: &Context, w: u32, h: u32) -> Texture2D {
    Texture2D::new_empty::<[f16; 4]>(
        ctx,
        w.max(1),
        h.max(1),
        Interpolation::Linear,
        Interpolation::Linear,
        None,
        Wrapping::ClampToEdge,
        Wrapping::ClampToEdge,
    )
}

fn boxed(
    ctx: &Context,
    center: Vec3,
    size: Vec3,
    color: Rgb,
    metallic: f32,
    roughness: f32,
) -> Gm<Mesh, PhysicalMaterial> {
    let mut mesh = Mesh::new(ctx, &CpuMesh::cube());
    mesh.set_transformation(
        Mat4::from_translation(center)
            * Mat4::from_nonuniform_scale(size.x / 2.0, size.y / 2.0, size.z / 2.0),
    );
    Gm::new(
        mesh,
        PhysicalMaterial {
            albedo: paint(color),
            metallic,
            roughness,
            ..Default::default()
        },
    )
}

impl Scene {
    pub fn new(ctx: &Context, width: u32, height: u32, colors: &Colors) -> Result<Self, String> {
        let shade = |accepted: u32| colors.cabinet_shade(accepted);
        let mut statics = Vec::new();

        // Room.
        let mut floor = Mesh::new(ctx, &CpuMesh::square());
        floor.set_transformation(Mat4::from_angle_x(degrees(-90.0)) * Mat4::from_scale(40.0));
        statics.push(Gm::new(
            floor,
            PhysicalMaterial {
                albedo: paint(shade(0x0f1d36)),
                metallic: 0.15,
                roughness: 0.75,
                ..Default::default()
            },
        ));
        statics.push(boxed(
            ctx,
            vec3(0.0, 15.0, -7.05),
            vec3(80.0, 30.0, 0.1),
            shade(0x0a1428),
            0.05,
            0.9,
        ));
        for x in [-11.0, -6.5, 6.5, 11.0] {
            statics.push(boxed(
                ctx,
                vec3(x, 15.0, -6.7),
                vec3(0.9, 30.0, 0.6),
                shade(0x0e1c38),
                0.1,
                0.85,
            ));
        }
        statics.push(boxed(
            ctx,
            vec3(0.0, 0.15, -6.85),
            vec3(80.0, 0.3, 0.2),
            shade(0x16294d),
            0.3,
            0.6,
        ));

        // Machine.
        statics.push(boxed(
            ctx,
            vec3(0.0, 0.15, 0.0),
            vec3(7.0, 0.3, 2.5),
            shade(0x0b1528),
            0.3,
            0.7,
        ));
        statics.push(boxed(
            ctx,
            vec3(0.0, 2.5, 0.0),
            vec3(6.6, 4.4, 2.2),
            shade(0x1d3a6b),
            0.6,
            0.42,
        ));
        statics.push(boxed(
            ctx,
            vec3(0.0, 4.77, 0.0),
            vec3(6.8, 0.14, 2.35),
            shade(0x274a85),
            0.7,
            0.35,
        ));
        let banks = [3.75f32, 2.5, 1.25];
        for b in banks {
            statics.push(boxed(
                ctx,
                vec3(0.0, b, 1.13),
                vec3(6.0, 1.15, 0.06),
                shade(0x070f20),
                0.2,
                0.8,
            ));
        }

        // Drums: one instanced cylinder side and one instanced textured face.
        let mut drum_transforms = Vec::new();
        let mut drums = Vec::new();
        for (bi, b) in banks.iter().enumerate() {
            for (row, letters_per_s) in ROW_SPEEDS.into_iter().enumerate() {
                for i in 0..12 {
                    let x = -2.585 + i as f32 * 0.47;
                    let y = b + 0.37 - row as f32 * 0.37;
                    drum_transforms.push(Mat4::from_translation(vec3(x, y, 1.27)));
                    drums.push(Drum {
                        letters_per_s,
                        start: ((i * 7 + bi * 11) % 26) as u8,
                    });
                }
            }
        }
        let n = drum_transforms.len();
        let side_instances = Instances {
            transformations: drum_transforms.clone(),
            ..Default::default()
        };
        let drum_sides = Gm::new(
            InstancedMesh::new(ctx, &side_instances, &tube(0.17, 0.22, 32)),
            PhysicalMaterial {
                albedo: paint(shade(0x3d64a6)),
                metallic: 0.8,
                roughness: 0.3,
                ..Default::default()
            },
        );
        let identity_uv = vec![Mat3::identity(); n];
        let face_instances = Instances {
            transformations: drum_transforms.clone(),
            texture_transformations: Some(identity_uv),
            ..Default::default()
        };
        let dial = dial_texture(256, colors);
        let drum_faces = Gm::new(
            InstancedMesh::new(ctx, &face_instances, &face_disc(0.17, 0.112, 48)),
            PhysicalMaterial {
                albedo: Srgba::WHITE,
                albedo_texture: Some(Texture2DRef::from_cpu_texture(ctx, &dial)),
                metallic: 0.2,
                roughness: 0.5,
                ..Default::default()
            },
        );

        // Status lamps, top left of the face.
        let mut lamps = Vec::new();
        for k in 0..3 {
            let mut m = Mesh::new(ctx, &CpuMesh::sphere(12));
            m.set_transformation(
                Mat4::from_translation(vec3(-3.0 + k as f32 * 0.22, 4.5, 1.13))
                    * Mat4::from_scale(0.06),
            );
            lamps.push(Gm::new(
                m,
                PhysicalMaterial {
                    albedo: paint(shade(0x2a4677)),
                    roughness: 1.0,
                    ..Default::default()
                },
            ));
        }

        // The lamp housing and its bulb, above the frame.
        let key_pos = vec3(0.4, 12.0, 2.6);
        let beam_apex = vec3(0.4, 11.94, 2.6);
        let key_target = vec3(0.0, 2.2, 0.4);
        statics.push(boxed(
            ctx,
            vec3(0.4, 12.2, 2.6),
            vec3(1.1, 0.5, 1.1),
            shade(0x0b1528),
            0.5,
            0.5,
        ));
        let mut bulb = Mesh::new(ctx, &CpuMesh::circle(24));
        bulb.set_transformation(
            Mat4::from_translation(vec3(0.4, 11.94, 2.6))
                * Mat4::from_angle_x(degrees(90.0))
                * Mat4::from_scale(0.4),
        );
        statics.push(Gm::new(
            bulb,
            PhysicalMaterial {
                albedo: Srgba::WHITE,
                emissive: Srgba::WHITE,
                ..Default::default()
            },
        ));

        // The beam: open cone from the lamp toward the aim point.
        // The beam hangs straight down from the lamp.
        let axis = vec3(0.0, -1.0, 0.0);
        let beam_h = 11.9;
        let mut beam_mesh = Mesh::new(ctx, &open_cone(3.4, beam_h, 64));
        beam_mesh.set_transformation(Mat4::from_translation(beam_apex));
        let beam = Gm::new(
            beam_mesh,
            BeamMaterial {
                apex: beam_apex,
                axis,
                height: beam_h,
                tint: vector(colors.light_shade(0x9cc8ff)),
                gain: BEAM_GAIN,
            },
        );

        // Lights.
        let mut key = KeyLight::new(
            ctx,
            key_pos,
            key_target,
            vector(colors.light_shade(0xd4e7ff)) * KEY_INTENSITY,
            0.36,
            0.6,
            30.0,
            1.2,
            4.0,
            colors.shadow_strength.clamp(0.0, 1.0),
        );
        {
            let casters: Vec<&dyn Geometry> = statics
                .iter()
                .filter(|g| g.aabb().max().y < 20.0 && g.aabb().max().z > -6.5)
                .map(|g| &g.geometry as &dyn Geometry)
                .chain([
                    &drum_sides.geometry as &dyn Geometry,
                    &drum_faces.geometry as &dyn Geometry,
                ])
                .collect();
            key.generate_shadow_map(&casters)
                .map_err(|e| e.to_string())?;
        }
        let rim = DirLight {
            direction: vec3(7.0, -6.0, 9.0),
            color: vector(colors.light_shade(0x5f9dff)) * RIM_INTENSITY,
        };
        let fill = DirLight {
            direction: vec3(-6.0, -3.0, -8.0),
            color: vector(colors.light_shade(0x1d3566)) * FILL_INTENSITY,
        };
        let hemi = AmbientLight::new(ctx, AMBIENT_INTENSITY, paint(colors.light_shade(0x22355e)));

        let mut scene = Self {
            ctx: ctx.clone(),
            camera: Camera::new_perspective(
                Viewport::new_at_origo(width, height),
                vec3(0.0, 4.2, 16.0),
                vec3(0.0, 3.4, 0.0),
                vec3(0.0, 1.0, 0.0),
                degrees(32.0),
                0.1,
                100.0,
            ),
            width,
            height,
            statics,
            lamps,
            drum_sides,
            drum_faces,
            drum_transforms,
            steps: vec![255; n],
            beam,
            key,
            rim,
            fill,
            hemi,
            targets: Targets::new(ctx, width, height),
            drums,
            fog: vector(shade(0x010307)),
        };
        scene.camera.tone_mapping = ToneMapping::None;
        scene.camera.color_mapping = ColorMapping::None;
        scene.look_from(motion::REST);
        Ok(scene)
    }

    /// Draw at another size from now on.
    pub fn resize(&mut self, width: u32, height: u32) {
        if (width, height) == (self.width, self.height) {
            return;
        }
        (self.width, self.height) = (width, height);
        self.camera
            .set_viewport(Viewport::new_at_origo(width, height));
        self.targets = Targets::new(&self.ctx, width, height);
    }

    /// The camera on its circle around the machine: radius 16, height 4.2, aimed at (0, 3.4, 0).
    pub fn look_from(&mut self, pose: Pose) {
        let (angle, lift) = (pose.angle as f32, pose.lift as f32);
        let position = vec3(angle.sin() * 16.0, 4.2 + lift, angle.cos() * 16.0);
        self.camera
            .set_view(position, vec3(0.0, 3.4, 0.0), vec3(0.0, 1.0, 0.0));
    }

    /// Ticks each drum in whole 1/26 turns from the simulation clock (seconds).
    fn update_drums(&mut self, t: f64) {
        let mut changed = false;
        let mut steps = self.steps.clone();
        for (i, drum) in self.drums.iter().enumerate() {
            let s = motion::drum_letter(t, drum.letters_per_s, drum.start);
            if steps[i] != s {
                steps[i] = s;
                changed = true;
            }
        }
        if !changed {
            return;
        }
        let tex: Vec<Mat3> = steps
            .iter()
            .map(|s| {
                // The dial starts a quarter turn from the top and turns clockwise.
                let a = (*s as f32 + 7.0) * TAU / 26.0;
                let (c, sn) = (a.cos(), a.sin());
                Mat3::new(
                    c,
                    sn,
                    0.0,
                    -sn,
                    c,
                    0.0,
                    0.5 - 0.5 * c + 0.5 * sn,
                    0.5 - 0.5 * sn - 0.5 * c,
                    1.0,
                )
            })
            .collect();
        self.drum_faces.geometry.set_instances(&Instances {
            transformations: self.drum_transforms.clone(),
            texture_transformations: Some(tex),
            ..Default::default()
        });
        self.steps = steps;
    }

    /// Draws one frame. `t` is the scene's clock in seconds; `running` lights the lamps.
    pub fn render(&mut self, t: f64, running: bool, effects: bool) {
        self.update_drums(t);
        for (i, lamp) in self.lamps.iter_mut().enumerate() {
            lamp.material.emissive = if motion::lamp_lit(running, t, i) {
                paint(rgb(0xff9a3c))
            } else {
                Srgba::BLACK
            };
        }

        let lights: [&dyn Light; 4] = [&self.key, &self.rim, &self.fill, &self.hemi];
        let mut objects: Vec<&dyn Object> = Vec::new();
        for s in &self.statics {
            objects.push(s);
        }
        for l in &self.lamps {
            objects.push(l);
        }
        objects.push(&self.drum_sides);
        objects.push(&self.drum_faces);

        let fog = self.fog;
        RenderTarget::new(
            self.targets.hdr_color.as_color_target(None),
            self.targets.hdr_depth.as_depth_target(),
        )
        .clear(ClearState::color_and_depth(fog.x, fog.y, fog.z, 1.0, 1.0))
        .render(&self.camera, objects, &lights);

        let (w, h) = (self.width as f32, self.height as f32);
        let vp_inv = (self.camera.projection() * self.camera.view())
            .invert()
            .unwrap_or(Mat4::identity());
        // Fog the opaque scene, then add the beam on top with the same depth buffer.
        self.targets
            .fogged
            .as_color_target(None)
            .apply_screen_effect(
                &FogPass {
                    scene: &self.targets.hdr_color,
                    depth: &self.targets.hdr_depth,
                    cam_pos: self.camera.position(),
                    view_proj_inv: vp_inv,
                    fog_color: fog,
                    fog_near: 13.0,
                    fog_far: 30.0,
                },
                &self.camera,
                &[],
                None,
                None,
            );
        RenderTarget::new(
            self.targets.fogged.as_color_target(None),
            self.targets.hdr_depth.as_depth_target(),
        )
        .render(&self.camera, [&self.beam as &dyn Object], &[]);
        if effects {
            // Bright pass to half resolution, blur, then a wider quarter-resolution blur.
            self.targets.half[0]
                .as_color_target(None)
                .apply_screen_effect(
                    &BloomPass {
                        source: &self.targets.fogged,
                        mode: 0,
                        step: vec2(1.0 / w, 1.0 / h),
                        threshold: BLOOM_THRESHOLD,
                    },
                    &self.camera,
                    &[],
                    None,
                    None,
                );
            let blur = |src: &Texture2D, dst: &Texture2D, dir: Vec2, cam: &Camera| {
                dst.as_color_target(None).apply_screen_effect(
                    &BloomPass {
                        source: src,
                        mode: 1,
                        step: dir,
                        threshold: 0.0,
                    },
                    cam,
                    &[],
                    None,
                    None,
                );
            };
            let (hw, hh) = (2.0 / w, 2.0 / h);
            blur(
                &self.targets.half[0],
                &self.targets.half[1],
                vec2(hw, 0.0),
                &self.camera,
            );
            blur(
                &self.targets.half[1],
                &self.targets.half[0],
                vec2(0.0, hh),
                &self.camera,
            );
            let (qw, qh) = (4.0 / w, 4.0 / h);
            blur(
                &self.targets.half[0],
                &self.targets.quarter[0],
                vec2(qw, 0.0),
                &self.camera,
            );
            blur(
                &self.targets.quarter[0],
                &self.targets.quarter[1],
                vec2(0.0, qh),
                &self.camera,
            );
            blur(
                &self.targets.quarter[1],
                &self.targets.quarter[0],
                vec2(qw, 0.0),
                &self.camera,
            );
            blur(
                &self.targets.quarter[0],
                &self.targets.quarter[1],
                vec2(0.0, qh),
                &self.camera,
            );
        }

        let comp = Composite {
            scene: &self.targets.fogged,
            depth: &self.targets.hdr_depth,
            bloom_wide: &self.targets.quarter[1],
            bloom_tight: &self.targets.half[0],
            effects,
            focus_point: vec3(0.0, 2.4, 1.1),
            cam_pos: self.camera.position(),
            view_proj_inv: vp_inv,
            texel: vec2(1.0 / w, 1.0 / h),
            bloom_strength: BLOOM_STRENGTH,
            dof_scale: DOF_SCALE,
            dof_max_px: DOF_MAX_PX,
        };
        self.targets.ldr.as_color_target(None).apply_screen_effect(
            &comp,
            &self.camera,
            &[],
            None,
            None,
        );
        RenderTarget::screen(&self.ctx, self.width, self.height).apply_screen_effect(
            &FxaaEffect::default(),
            &self.camera,
            &[],
            Some(ColorTexture::Single(&self.targets.ldr)),
            None,
        );
    }
}
