//! The key spotlight: a spot light with a soft penumbra and a wide, rotated PCF
//! shadow filter. three-d's own spot light uses a four-tap filter with a tiny
//! radius, so this is a small custom `Light` with its own shader.

use three_d::*;

/// The surface response used by the accepted reference (three.js 0.147 with its non-physical
/// light units): Lambert diffuse plus GGX specular with a Smith-correlated visibility term
/// and a Schlick fresnel that reaches full strength at grazing angles. three-d's own
/// response damps that fresnel for rough surfaces, which makes the rim light too weak on
/// the floor, so every light here uses this function instead.
/// `light` is colour times intensity times attenuation, without any factor of pi.
fn brdf_source(i: u32) -> String {
    format!(
        "
        vec3 three_brdf{i}(vec3 light, vec3 L, vec3 albedo, vec3 V, vec3 N, float metallic, float roughness)
        {{
            float NdL = clamp(dot(N, L), 0.0, 1.0);
            if (NdL <= 0.0) {{ return vec3(0.0); }}
            float NdV = clamp(abs(dot(N, V)) + 1e-5, 0.0, 1.0);
            vec3 H = normalize(L + V);
            float NdH = clamp(dot(N, H), 0.0, 1.0);
            float VdH = clamp(dot(V, H), 0.0, 1.0);
            float rough = max(roughness, 0.0525);
            float alpha = rough * rough;
            float a2 = alpha * alpha;
            vec3 diffuse = albedo * (1.0 - metallic);
            vec3 f0 = mix(vec3(0.04), albedo, metallic);
            float fres = exp2((-5.55473 * VdH - 6.98316) * VdH);
            vec3 F = f0 * (1.0 - fres) + vec3(fres);
            float gv = NdL * sqrt(a2 + (1.0 - a2) * NdV * NdV);
            float gl = NdV * sqrt(a2 + (1.0 - a2) * NdL * NdL);
            float Vis = 0.5 / max(gv + gl, 1e-6);
            float den = NdH * NdH * (a2 - 1.0) + 1.0;
            float D = a2 / (PI * den * den);
            return (diffuse + PI * F * Vis * D) * light * NdL;
        }}
        "
    )
}

pub struct KeyLight {
    context: Context,
    pub position: Vec3,
    pub direction: Vec3,
    /// Linear colour already multiplied by intensity.
    pub color: Vec3,
    pub cutoff: f32,
    pub penumbra: f32,
    /// Cut-off distance and decay exponent: pow(saturate(1 - d / distance), decay).
    pub distance: f32,
    pub decay: f32,
    /// Shadow filter radius in shadow-map texels.
    pub shadow_radius_texels: f32,
    /// 0 for no shadow, 1 for a full one.
    pub shadow_strength: f32,
    shadow_size: u32,
    shadow_texture: Option<DepthTexture2D>,
    shadow_matrix: Mat4,
}

impl KeyLight {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        context: &Context,
        position: Vec3,
        target: Vec3,
        color: Vec3,
        cutoff: f32,
        penumbra: f32,
        distance: f32,
        decay: f32,
        shadow_radius_texels: f32,
        shadow_strength: f32,
    ) -> Self {
        Self {
            context: context.clone(),
            position,
            direction: (target - position).normalize(),
            color,
            cutoff,
            penumbra,
            distance,
            decay,
            shadow_radius_texels,
            shadow_strength,
            shadow_size: 2048,
            shadow_texture: None,
            shadow_matrix: Mat4::identity(),
        }
    }

    /// Renders the casters into a 2048 depth map. The scene is static, so this runs once.
    pub fn generate_shadow_map(&mut self, casters: &[&dyn Geometry]) -> Result<(), RendererError> {
        let up = if self.direction.x.abs() > 0.9 {
            vec3(0.0, 1.0, 0.0).cross(self.direction).normalize()
        } else {
            vec3(1.0, 0.0, 0.0).cross(self.direction).normalize()
        };
        let camera = Camera::new_perspective(
            Viewport::new_at_origo(self.shadow_size, self.shadow_size),
            self.position,
            self.position + self.direction,
            up,
            radians(self.cutoff * 2.0 * 1.05),
            3.0,
            30.0,
        );
        let bias = Mat4::new(
            0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5, 0.5, 0.5, 1.0,
        );
        self.shadow_matrix = bias * camera.projection() * camera.view();
        let texture = DepthTexture2D::new::<f32>(
            &self.context,
            self.shadow_size,
            self.shadow_size,
            Wrapping::ClampToEdge,
            Wrapping::ClampToEdge,
        );
        let depth_material = DepthMaterial {
            render_states: RenderStates {
                write_mask: WriteMask::DEPTH,
                ..Default::default()
            },
            ..Default::default()
        };
        texture
            .as_depth_target()
            .clear(ClearState::default())
            .write::<RendererError>(|| {
                for g in casters {
                    render_with_material(&self.context, &camera, g, &depth_material, &[])?;
                }
                Ok(())
            })?;
        self.shadow_texture = Some(texture);
        Ok(())
    }
}

impl Light for KeyLight {
    fn shader_source(&self, i: u32) -> String {
        let shadow_decl = format!(
            "uniform sampler2D shadowMap{i}; uniform mat4 shadowMVP{i}; uniform float shadowRadius{i}; uniform float shadowStrength{i};"
        );
        let shadow_call = format!(
            "result *= mix(1.0, soft_shadow{i}(light_direction, normal, shadowMap{i}, shadowMVP{i}, position, shadowRadius{i}), shadowStrength{i});"
        );
        let brdf = brdf_source(i);
        format!(
            "
            {brdf}
            {shadow_decl}
            uniform vec3 color{i};
            uniform float distanceCut{i};
            uniform float decay{i};
            uniform vec3 position{i};
            uniform float cutoff{i};
            uniform float penumbra{i};
            uniform vec3 direction{i};

            // Tighter bias than three-d's built-in test, so contact shadows do not leak.
            float visible{i}(vec3 L, vec3 N, sampler2D sm, vec4 sc, vec2 off)
            {{
                vec2 uv = (sc.xy + off) / sc.w;
                if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {{ return 1.0; }}
                float occluder = texture(sm, uv).x;
                if (occluder > 0.999) {{ return 1.0; }}
                float bias = 0.0007 + 0.002 * (1.0 - clamp(dot(N, L), 0.0, 1.0));
                return occluder > sc.z / sc.w - bias ? 1.0 : 0.0;
            }}

            float soft_shadow{i}(vec3 L, vec3 N, sampler2D sm, mat4 mvp, vec3 p, float radius)
            {{
                vec4 sc = mvp * vec4(p, 1.0);
                float rot = 6.2831853 * fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
                float v = 0.0;
                for (int k = 0; k < 16; k++) {{
                    float fk = float(k);
                    float r = sqrt((fk + 0.5) / 16.0);
                    float a = fk * 2.39996323 + rot;
                    vec2 o = vec2(cos(a), sin(a)) * r * radius;
                    v += visible{i}(L, N, sm, sc, o * sc.w);
                }}
                return v / 16.0;
            }}

            vec3 calculate_lighting{i}(vec3 surface_color, vec3 position, vec3 normal, vec3 view_direction, float metallic, float roughness, float occlusion)
            {{
                vec3 light_direction = position{i} - position;
                float distance = length(light_direction);
                light_direction = light_direction / distance;
                float angle_cos = dot(-light_direction, normalize(direction{i}));
                float cone_cos = cos(cutoff{i});
                float penumbra_cos = cos(cutoff{i} * (1.0 - penumbra{i}));
                vec3 result = vec3(0.0);
                if (angle_cos > cone_cos && distance < distanceCut{i}) {{
                    vec3 light_color = color{i} * pow(clamp(1.0 - distance / distanceCut{i}, 0.0, 1.0), decay{i});
                    float spot = smoothstep(cone_cos, penumbra_cos, angle_cos);
                    result = three_brdf{i}(light_color, light_direction, surface_color, view_direction, normal, metallic, roughness) * spot;
                    {shadow_call}
                }}
                return result;
            }}
            "
        )
    }

    fn use_uniforms(&self, program: &Program, i: u32) {
        if let Some(tex) = &self.shadow_texture {
            program.use_depth_texture(&format!("shadowMap{i}"), tex);
            program.use_uniform(&format!("shadowMVP{i}"), self.shadow_matrix);
            program.use_uniform(
                &format!("shadowRadius{i}"),
                self.shadow_radius_texels / self.shadow_size as f32,
            );
            program.use_uniform(&format!("shadowStrength{i}"), self.shadow_strength);
        }
        program.use_uniform(&format!("color{i}"), self.color);
        program.use_uniform(&format!("distanceCut{i}"), self.distance);
        program.use_uniform(&format!("decay{i}"), self.decay);
        program.use_uniform(&format!("position{i}"), self.position);
        program.use_uniform(&format!("direction{i}"), self.direction);
        program.use_uniform(&format!("cutoff{i}"), self.cutoff);
        program.use_uniform(&format!("penumbra{i}"), self.penumbra);
    }

    fn id(&self) -> LightId {
        LightId(0x10)
    }
}

/// A directional light with no shadow, using the same surface response as `KeyLight`.
pub struct DirLight {
    /// Direction the light travels.
    pub direction: Vec3,
    /// Linear colour already multiplied by intensity.
    pub color: Vec3,
}

impl Light for DirLight {
    fn shader_source(&self, i: u32) -> String {
        let brdf = brdf_source(i);
        format!(
            "
            {brdf}
            uniform vec3 color{i};
            uniform vec3 direction{i};
            vec3 calculate_lighting{i}(vec3 surface_color, vec3 position, vec3 normal, vec3 view_direction, float metallic, float roughness, float occlusion)
            {{
                return three_brdf{i}(color{i}, -normalize(direction{i}), surface_color, view_direction, normal, metallic, roughness);
            }}
            "
        )
    }
    fn use_uniforms(&self, program: &Program, i: u32) {
        program.use_uniform(&format!("color{i}"), self.color);
        program.use_uniform(&format!("direction{i}"), self.direction.normalize());
    }
    fn id(&self) -> LightId {
        LightId(0x12)
    }
}
