//! The room, the machine, the lights, the beam and the render pipeline.

use crate::dial::dial_texture;
use crate::geom::{face_disc, open_cone, tube};
use crate::light::{DirLight, KeyLight};
use crate::post::{BloomPass, Composite, FogPass};
use three_d::*;

const TAU: f32 = std::f32::consts::TAU;

/// The reference page feeds its hex colours into the shading maths as plain
/// numbers and applies gamma at the end. To get the same look, a hex colour is
/// treated as a linear value: encode it so three-d's sRGB-to-linear step
/// hands the shader the original numbers back.
fn enc(v: f32) -> f32 {
    if v <= 0.0031308 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}
pub fn hex(rgb: u32) -> Srgba {
    let c = |s: u32| ((rgb >> s) & 255) as f32 / 255.0;
    Srgba::from([enc(c(16)), enc(c(8)), enc(c(0)), 1.0])
}
fn hexv(rgb: u32) -> Vec3 {
    let c = |s: u32| ((rgb >> s) & 255) as f32 / 255.0;
    vec3(c(16), c(8), c(0))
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

/// Tunable numbers. Exposed to the page so the look can be tuned without a rebuild.
pub struct Params {
    pub key_intensity: f32,
    pub rim_intensity: f32,
    pub fill_intensity: f32,
    pub hemi_intensity: f32,
    pub bloom_strength: f32,
    pub bloom_threshold: f32,
    pub dof_scale: f32,
    pub dof_max_px: f32,
    pub beam_gain: f32,
    pub lamp_glow: f32,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            key_intensity: 4.2,
            rim_intensity: 0.7,
            fill_intensity: 0.1,
            hemi_intensity: 0.05,
            bloom_strength: 0.6,
            bloom_threshold: 0.8,
            dof_scale: 0.0009,
            dof_max_px: 7.2,
            beam_gain: 0.2,
            lamp_glow: 1.0,
        }
    }
}

pub struct Scene {
    ctx: Context,
    pub params: Params,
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
    hdr_color: Texture2D,
    hdr_depth: DepthTexture2D,
    fogged: Texture2D,
    ldr: Texture2D,
    half: [Texture2D; 2],
    quarter: [Texture2D; 2],
    /// Instanced-mesh geometry for the drum placement.
    drum_rates: Vec<(f32, u32)>,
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
    rgb: u32,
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
            albedo: hex(rgb),
            metallic,
            roughness,
            ..Default::default()
        },
    )
}

impl Scene {
    pub fn new(ctx: &Context, width: u32, height: u32) -> Result<Self, String> {
        let mut statics = Vec::new();

        // Room.
        let mut floor = Mesh::new(ctx, &CpuMesh::square());
        floor.set_transformation(
            Mat4::from_angle_x(degrees(-90.0)) * Mat4::from_scale(40.0),
        );
        statics.push(Gm::new(
            floor,
            PhysicalMaterial {
                albedo: hex(0x0f1d36),
                metallic: 0.15,
                roughness: 0.75,
                ..Default::default()
            },
        ));
        statics.push(boxed(ctx, vec3(0.0, 15.0, -7.05), vec3(80.0, 30.0, 0.1), 0x0a1428, 0.05, 0.9));
        for x in [-11.0, -6.5, 6.5, 11.0] {
            statics.push(boxed(ctx, vec3(x, 15.0, -6.7), vec3(0.9, 30.0, 0.6), 0x0e1c38, 0.1, 0.85));
        }
        statics.push(boxed(ctx, vec3(0.0, 0.15, -6.85), vec3(80.0, 0.3, 0.2), 0x16294d, 0.3, 0.6));

        // Machine.
        statics.push(boxed(ctx, vec3(0.0, 0.15, 0.0), vec3(7.0, 0.3, 2.5), 0x0b1528, 0.3, 0.7));
        statics.push(boxed(ctx, vec3(0.0, 2.5, 0.0), vec3(6.6, 4.4, 2.2), 0x1d3a6b, 0.6, 0.42));
        statics.push(boxed(ctx, vec3(0.0, 4.77, 0.0), vec3(6.8, 0.14, 2.35), 0x274a85, 0.7, 0.35));
        let banks = [3.75f32, 2.5, 1.25];
        for b in banks {
            statics.push(boxed(ctx, vec3(0.0, b, 1.13), vec3(6.0, 1.15, 0.06), 0x070f20, 0.2, 0.8));
        }

        // Drums: one instanced cylinder side and one instanced textured face.
        let mut drum_transforms = Vec::new();
        let mut drum_rates = Vec::new();
        for (bi, b) in banks.iter().enumerate() {
            for row in 0..3 {
                let rate = [26.0 / 2.6, 26.0 / 9.0, 26.0 / 26.0][row];
                for i in 0..12 {
                    let x = -2.585 + i as f32 * 0.47;
                    let y = b + 0.37 - row as f32 * 0.37;
                    drum_transforms.push(Mat4::from_translation(vec3(x, y, 1.27)));
                    drum_rates.push((rate, ((i * 7 + bi * 11) % 26) as u32));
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
                albedo: hex(0x3d64a6),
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
        // The dial is stored as display values; encode so the shader sees them unchanged.
        // The dial is decoded from sRGB when it is built (see dial.rs).
        let dial = dial_texture(256);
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
                Mat4::from_translation(vec3(-3.0 + k as f32 * 0.22, 4.5, 1.13)) * Mat4::from_scale(0.06),
            );
            lamps.push(Gm::new(
                m,
                PhysicalMaterial {
                    albedo: hex(0x2a4677),
                    roughness: 1.0,
                    ..Default::default()
                },
            ));
        }

        // The lamp housing and its bulb, above the frame.
        let key_pos = vec3(0.4, 12.0, 2.6);
        let beam_apex = vec3(0.4, 11.94, 2.6);
        let key_target = vec3(0.0, 2.2, 0.4);
        statics.push(boxed(ctx, vec3(0.4, 12.2, 2.6), vec3(1.1, 0.5, 1.1), 0x0b1528, 0.5, 0.5));
        let mut bulb = Mesh::new(ctx, &CpuMesh::circle(24));
        bulb.set_transformation(
            Mat4::from_translation(vec3(0.4, 11.94, 2.6)) * Mat4::from_angle_x(degrees(90.0)) * Mat4::from_scale(0.4),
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
        // The reference beam hangs straight down from the lamp.
        let axis = vec3(0.0, -1.0, 0.0);
        let beam_h = 11.9;
        let mut beam_mesh = Mesh::new(ctx, &open_cone(3.4, beam_h, 64));
        beam_mesh.set_transformation(
            Mat4::from_translation(beam_apex),
        );
        let beam = Gm::new(
            beam_mesh,
            BeamMaterial {
                apex: beam_apex,
                axis,
                height: beam_h,
                tint: hexv(0x9cc8ff),
                gain: 0.2,
            },
        );

        // Lights.
        let mut key = KeyLight::new(
            ctx,
            key_pos,
            key_target,
            hexv(0xd4e7ff) * 4.2,
            0.36,
            0.6,
            30.0,
            1.2,
            4.0,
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
            key.generate_shadow_map(&casters).map_err(|e| e.to_string())?;
        }
        let rim = DirLight { direction: vec3(7.0, -6.0, 9.0), color: hexv(0x5f9dff) * 0.7 };
        let fill = DirLight { direction: vec3(-6.0, -3.0, -8.0), color: hexv(0x1d3566) * 0.1 };
        let hemi = AmbientLight::new(ctx, 0.07, hex(0x22355e));

        let mut scene = Self {
            ctx: ctx.clone(),
            params: Params::default(),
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
            hdr_color: hdr_tex(ctx, width, height),
            fogged: hdr_tex(ctx, width, height),
            ldr: Texture2D::new_empty::<[u8; 4]>(ctx, width, height, Interpolation::Linear, Interpolation::Linear, None, Wrapping::ClampToEdge, Wrapping::ClampToEdge),
            hdr_depth: DepthTexture2D::new::<f32>(
                ctx,
                width,
                height,
                Wrapping::ClampToEdge,
                Wrapping::ClampToEdge,
            ),
            half: [hdr_tex(ctx, width / 2, height / 2), hdr_tex(ctx, width / 2, height / 2)],
            quarter: [hdr_tex(ctx, width / 4, height / 4), hdr_tex(ctx, width / 4, height / 4)],
            drum_rates,
        };
        scene.camera.tone_mapping = ToneMapping::None;
        scene.camera.color_mapping = ColorMapping::None;
        scene.set_camera_angle(0.55, 0.0);
        Ok(scene)
    }

    /// Orbit the camera: radius 16, height 4.2, aimed at (0, 3.4, 0).
    pub fn set_camera_angle(&mut self, angle: f32, bob: f32) {
        let pos = vec3(angle.sin() * 16.0, 4.2 + bob, angle.cos() * 16.0);
        self.camera.set_view(pos, vec3(0.0, 3.4, 0.0), vec3(0.0, 1.0, 0.0));
    }

    /// Ticks each drum in whole 1/26 turns from the simulation clock (seconds).
    fn update_drums(&mut self, t: f64) {
        let mut changed = false;
        let mut steps = self.steps.clone();
        for (i, (rate, offset)) in self.drum_rates.iter().enumerate() {
            let s = ((t * *rate as f64).floor() as i64 + *offset as i64).rem_euclid(26) as u8;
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
                // The reference cap texture starts a quarter turn from the top and turns clockwise.
                let a = (*s as f32 + 7.0) * TAU / 26.0;
                let (c, sn) = (a.cos(), a.sin());
                Mat3::new(c, sn, 0.0, -sn, c, 0.0, 0.5 - 0.5 * c + 0.5 * sn, 0.5 - 0.5 * sn - 0.5 * c, 1.0)
            })
            .collect();
        self.drum_faces.geometry.set_instances(&Instances {
            transformations: self.drum_transforms.clone(),
            texture_transformations: Some(tex),
            ..Default::default()
        });
        self.steps = steps;
    }

    /// Draws one frame. `t` is the simulation clock in seconds; `running` lights the lamps.
    pub fn render(&mut self, t: f64, running: bool, effects: bool) {
        self.update_drums(t);
        let p = &self.params;
        // Same pattern as the reference: lamp 0 always on while running, the others blink.
        for (i, l) in self.lamps.iter_mut().enumerate() {
            let on = running && (i == 0 || ((t * 3.0 + i as f64).floor() as i64) % 2 != 0);
            l.material.emissive = if on { hex_scaled(0xff9a3c, 1.0) } else { Srgba::BLACK };
        }
        self.key.color = hexv(0xd4e7ff) * p.key_intensity;
        self.rim.color = hexv(0x5f9dff) * p.rim_intensity;
        self.fill.color = hexv(0x1d3566) * p.fill_intensity;
        self.hemi.intensity = p.hemi_intensity;
        self.beam.material.gain = p.beam_gain;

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

        let bg = (1.0 / 255.0, 3.0 / 255.0, 7.0 / 255.0);
        RenderTarget::new(self.hdr_color.as_color_target(None), self.hdr_depth.as_depth_target())
            .clear(ClearState::color_and_depth(bg.0, bg.1, bg.2, 1.0, 1.0))
            .render(&self.camera, objects, &lights);

        let (w, h) = (self.width as f32, self.height as f32);
        let vp_inv = (self.camera.projection() * self.camera.view()).invert().unwrap();
        let fog_color = vec3(1.0 / 255.0, 3.0 / 255.0, 7.0 / 255.0);
        // Fog the opaque scene, then add the beam on top with the same depth buffer.
        self.fogged.as_color_target(None).apply_screen_effect(
            &FogPass {
                scene: &self.hdr_color,
                depth: &self.hdr_depth,
                cam_pos: self.camera.position(),
                view_proj_inv: vp_inv,
                fog_color,
                fog_near: 13.0,
                fog_far: 30.0,
            },
            &self.camera, &[], None, None,
        );
        RenderTarget::new(self.fogged.as_color_target(None), self.hdr_depth.as_depth_target())
            .render(&self.camera, [&self.beam as &dyn Object], &[]);
        if effects {
            // Bright pass to half resolution, blur, then a wider quarter-resolution blur.
            self.half[0].as_color_target(None).apply_screen_effect(
                &BloomPass { source: &self.fogged, mode: 0, step: vec2(1.0 / w, 1.0 / h), threshold: p.bloom_threshold },
                &self.camera, &[], None, None,
            );
            let blur = |src: &Texture2D, dst: &Texture2D, dir: Vec2, cam: &Camera| {
                dst.as_color_target(None).apply_screen_effect(
                    &BloomPass { source: src, mode: 1, step: dir, threshold: 0.0 },
                    cam, &[], None, None,
                );
            };
            let (hw, hh) = (2.0 / w, 2.0 / h);
            blur(&self.half[0], &self.half[1], vec2(hw, 0.0), &self.camera);
            blur(&self.half[1], &self.half[0], vec2(0.0, hh), &self.camera);
            let (qw, qh) = (4.0 / w, 4.0 / h);
            blur(&self.half[0], &self.quarter[0], vec2(qw, 0.0), &self.camera);
            blur(&self.quarter[0], &self.quarter[1], vec2(0.0, qh), &self.camera);
            blur(&self.quarter[1], &self.quarter[0], vec2(qw, 0.0), &self.camera);
            blur(&self.quarter[0], &self.quarter[1], vec2(0.0, qh), &self.camera);
        }

        let comp = Composite {
            scene: &self.fogged,
            depth: &self.hdr_depth,
            bloom_wide: &self.quarter[1],
            bloom_tight: &self.half[0],
            effects,
            focus_point: vec3(0.0, 2.4, 1.1),
            cam_pos: self.camera.position(),
            view_proj_inv: vp_inv,
            texel: vec2(1.0 / w, 1.0 / h),
            bloom_strength: p.bloom_strength,
            dof_scale: p.dof_scale,
            dof_max_px: p.dof_max_px,
        };
        self.ldr.as_color_target(None).apply_screen_effect(&comp, &self.camera, &[], None, None);
        RenderTarget::screen(&self.ctx, self.width, self.height).apply_screen_effect(
            &FxaaEffect::default(),
            &self.camera,
            &[],
            Some(ColorTexture::Single(&self.ldr)),
            None,
        );
    }
}

/// A hex colour scaled above 1.0 for emissive surfaces. The result is encoded
/// the same way as `hex`, so the shader sees `rgb * scale` in linear terms.
fn hex_scaled(rgb: u32, scale: f32) -> Srgba {
    let v = hexv(rgb) * scale;
    Srgba::from([enc(v.x.min(1.0)), enc(v.y.min(1.0)), enc(v.z.min(1.0)), 1.0])
}
