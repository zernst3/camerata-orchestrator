//! Bloom and depth of field. three-d 0.19 ships neither (its effects are fog,
//! FXAA, water and plain copies), so these are our own full-screen passes
//! written against three-d's `Effect` trait.

use three_d::*;

const HEADER: &str = "
in vec2 uvs;
layout (location = 0) out vec4 outColor;
";

fn no_blend_states() -> RenderStates {
    RenderStates {
        write_mask: WriteMask::COLOR,
        depth_test: DepthTest::Always,
        ..Default::default()
    }
}

/// Pass 1 and the blur passes share this: threshold or a separable gaussian.
pub struct BloomPass<'a> {
    pub source: &'a Texture2D,
    /// 0 = bright pass, 1 = blur
    pub mode: u32,
    /// Blur step in uv units (texel size times direction).
    pub step: Vec2,
    pub threshold: f32,
}

impl Effect for BloomPass<'_> {
    fn fragment_shader_source(
        &self,
        _l: &[&dyn Light],
        _c: Option<ColorTexture>,
        _d: Option<DepthTexture>,
    ) -> String {
        format!(
            "{HEADER}
            uniform sampler2D src;
            uniform uint mode;
            uniform vec2 stepUv;
            uniform float threshold;
            void main() {{
                if (mode == 0u) {{
                    // 2x2 box tap from the full-resolution scene, then a soft threshold.
                    vec2 t = stepUv;
                    vec3 c = texture(src, uvs + t * vec2(-0.5, -0.5)).rgb
                           + texture(src, uvs + t * vec2( 0.5, -0.5)).rgb
                           + texture(src, uvs + t * vec2(-0.5,  0.5)).rgb
                           + texture(src, uvs + t * vec2( 0.5,  0.5)).rgb;
                    c *= 0.25;
                    float l = max(max(c.r, c.g), c.b);
                    float w = max(l - threshold, 0.0) / max(l, 1e-4);
                    outColor = vec4(c * w, 1.0);
                }} else {{
                    // 9-tap gaussian in 5 bilinear taps.
                    vec3 c = texture(src, uvs).rgb * 0.2270270270;
                    c += texture(src, uvs + stepUv * 1.3846153846).rgb * 0.3162162162;
                    c += texture(src, uvs - stepUv * 1.3846153846).rgb * 0.3162162162;
                    c += texture(src, uvs + stepUv * 3.2307692308).rgb * 0.0702702703;
                    c += texture(src, uvs - stepUv * 3.2307692308).rgb * 0.0702702703;
                    outColor = vec4(c, 1.0);
                }}
            }}"
        )
    }
    fn id(&self, _c: Option<ColorTexture>, _d: Option<DepthTexture>) -> EffectMaterialId {
        EffectMaterialId(0x1001)
    }
    fn use_uniforms(
        &self,
        program: &Program,
        _v: &dyn Viewer,
        _l: &[&dyn Light],
        _c: Option<ColorTexture>,
        _d: Option<DepthTexture>,
    ) {
        program.use_texture("src", self.source);
        program.use_uniform("mode", self.mode);
        program.use_uniform("stepUv", self.step);
        program.use_uniform("threshold", self.threshold);
    }
    fn render_states(&self) -> RenderStates {
        no_blend_states()
    }
}

/// The final pass: depth of field, fog to black, bloom add, gamma, dither.
pub struct Composite<'a> {
    pub scene: &'a Texture2D,
    pub depth: &'a DepthTexture2D,
    pub bloom_wide: &'a Texture2D,
    pub bloom_tight: &'a Texture2D,
    pub effects: bool,
    pub focus_point: Vec3,
    pub cam_pos: Vec3,
    pub view_proj_inv: Mat4,
    pub texel: Vec2,
    pub bloom_strength: f32,
    pub dof_scale: f32,
    pub dof_max_px: f32,
}

impl Effect for Composite<'_> {
    fn fragment_shader_source(
        &self,
        _l: &[&dyn Light],
        _c: Option<ColorTexture>,
        _d: Option<DepthTexture>,
    ) -> String {
        format!(
            "{HEADER}
            uniform sampler2D scene;
            uniform sampler2D depthTex;
            uniform sampler2D bloomWide;
            uniform sampler2D bloomTight;
            uniform float effectsOn;
            uniform vec3 focusPoint;
            uniform vec3 camPos;
            uniform mat4 viewProjInv;
            uniform vec2 texel;
            uniform float bloomStrength;
            uniform float dofScale;
            uniform float dofMaxPx;
            float dist_at(vec2 uv) {{
                float d = texture(depthTex, uv).x;
                vec4 p = viewProjInv * vec4(uv * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
                return length(p.xyz / p.w - camPos);
            }}
            // Circle of confusion in pixels: zero at the focus distance.
            float coc_at(float d, float focus) {{
                return clamp(dofScale * abs(d - focus) / texel.y, 0.0, dofMaxPx);
            }}
            vec3 to_srgb(vec3 c) {{
                vec3 lo = c * 12.92;
                vec3 hi = 1.055 * pow(max(c, vec3(0.0)), vec3(1.0 / 2.4)) - 0.055;
                return mix(lo, hi, step(vec3(0.0031308), c));
            }}
            void main() {{
                bool effects = effectsOn > 0.5;
                float focus = length(focusPoint - camPos);
                float d0 = dist_at(uvs);
                vec3 col = texture(scene, uvs).rgb;
                if (effects) {{
                    float coc = coc_at(d0, focus);
                    if (coc > 0.4) {{
                        // Golden-angle gather. Taps that are sharper than their own offset
                        // are down-weighted so in-focus edges do not bleed into blur.
                        vec3 acc = col;
                        float wsum = 1.0;
                        for (int k = 1; k <= 20; k++) {{
                            float fk = float(k);
                            float r = sqrt(fk / 20.0) * coc;
                            float a = fk * 2.39996323;
                            vec2 uv = uvs + vec2(cos(a), sin(a)) * r * texel;
                            float tap_coc = coc_at(dist_at(uv), focus);
                            float w = clamp(tap_coc / max(r, 0.5), 0.0, 1.0);
                            acc += texture(scene, uv).rgb * w;
                            wsum += w;
                        }}
                        col = acc / wsum;
                    }}
                }}
                if (effects) {{
                    col += bloomStrength * (0.55 * texture(bloomWide, uvs).rgb + 0.45 * texture(bloomTight, uvs).rgb);
                }}
                col = to_srgb(col);
                float n = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
                col += (n - 0.5) / 255.0;
                outColor = vec4(col, 1.0);
            }}"
        )
    }
    fn id(&self, _c: Option<ColorTexture>, _d: Option<DepthTexture>) -> EffectMaterialId {
        EffectMaterialId(0x1002)
    }
    fn use_uniforms(
        &self,
        program: &Program,
        _v: &dyn Viewer,
        _l: &[&dyn Light],
        _c: Option<ColorTexture>,
        _d: Option<DepthTexture>,
    ) {
        program.use_texture("scene", self.scene);
        program.use_depth_texture("depthTex", self.depth);
        program.use_texture("bloomWide", self.bloom_wide);
        program.use_texture("bloomTight", self.bloom_tight);
        program.use_uniform("effectsOn", if self.effects { 1.0f32 } else { 0.0 });
        program.use_uniform("focusPoint", self.focus_point);
        program.use_uniform("camPos", self.cam_pos);
        program.use_uniform("viewProjInv", self.view_proj_inv);
        program.use_uniform("texel", self.texel);
        program.use_uniform("bloomStrength", self.bloom_strength);
        program.use_uniform("dofScale", self.dof_scale);
        program.use_uniform("dofMaxPx", self.dof_max_px);
    }
    fn render_states(&self) -> RenderStates {
        no_blend_states()
    }
}

/// Linear fog to a flat colour, applied to the opaque scene before the beam is added,
/// so the additive beam stays unfogged like the reference (its shader has no fog).
pub struct FogPass<'a> {
    pub scene: &'a Texture2D,
    pub depth: &'a DepthTexture2D,
    pub cam_pos: Vec3,
    pub view_proj_inv: Mat4,
    pub fog_color: Vec3,
    pub fog_near: f32,
    pub fog_far: f32,
}

impl Effect for FogPass<'_> {
    fn fragment_shader_source(
        &self,
        _l: &[&dyn Light],
        _c: Option<ColorTexture>,
        _d: Option<DepthTexture>,
    ) -> String {
        format!(
            "{HEADER}
            uniform sampler2D scene;
            uniform sampler2D depthTex;
            uniform vec3 camPos;
            uniform mat4 viewProjInv;
            uniform vec3 fogColor;
            uniform float fogNear;
            uniform float fogFar;
            void main() {{
                float d = texture(depthTex, uvs).x;
                vec4 p = viewProjInv * vec4(uvs * 2.0 - 1.0, d * 2.0 - 1.0, 1.0);
                float dist = length(p.xyz / p.w - camPos);
                float f = clamp((dist - fogNear) / (fogFar - fogNear), 0.0, 1.0);
                outColor = vec4(mix(texture(scene, uvs).rgb, fogColor, f), 1.0);
            }}"
        )
    }
    fn id(&self, _c: Option<ColorTexture>, _d: Option<DepthTexture>) -> EffectMaterialId {
        EffectMaterialId(0x1003)
    }
    fn use_uniforms(
        &self,
        program: &Program,
        _v: &dyn Viewer,
        _l: &[&dyn Light],
        _c: Option<ColorTexture>,
        _d: Option<DepthTexture>,
    ) {
        program.use_texture("scene", self.scene);
        program.use_depth_texture("depthTex", self.depth);
        program.use_uniform("camPos", self.cam_pos);
        program.use_uniform("viewProjInv", self.view_proj_inv);
        program.use_uniform("fogColor", self.fog_color);
        program.use_uniform("fogNear", self.fog_near);
        program.use_uniform("fogFar", self.fog_far);
    }
    fn render_states(&self) -> RenderStates {
        no_blend_states()
    }
}
