//! The colours of the scene, all of them worked out from four values.
//!
//! The accepted picture has some twenty shades. Each one is kept as its proportion to the value it
//! belongs to, so [`Colors::default`] gives the accepted picture exactly and any other set tints the
//! whole machine. Plain arithmetic; the app's own tests compile this file too.

/// Red, green and blue, 0 to 1.
pub type Rgb = [f32; 3];

/// The four values the app hands over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// The machine's body, as 0xRRGGBB. Its frame, recesses, drum sides and the room follow it.
    pub cabinet: u32,
    /// The disc in the middle of a drum's face. The ring, the letters and the hub follow it.
    pub drum_face: u32,
    /// The spotlight. The rim light, the fill light and the beam follow it.
    pub light: u32,
    /// 0 for no shadows, 1 for the accepted ones.
    pub shadow_strength: f32,
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            cabinet: 0x1d3a6b,
            drum_face: 0x21407a,
            light: 0xd4e7ff,
            shadow_strength: 1.0,
        }
    }
}

pub fn rgb(hex: u32) -> Rgb {
    [16, 8, 0].map(|shift| ((hex >> shift) & 255) as f32 / 255.0)
}

/// `shade` of the accepted picture, moved the way `value` differs from the `accepted` one.
fn follow(value: u32, accepted: u32, shade: u32) -> Rgb {
    let (value, accepted, shade) = (rgb(value), rgb(accepted), rgb(shade));
    std::array::from_fn(|i| (value[i] / accepted[i] * shade[i]).min(1.0))
}

impl Colors {
    /// A shade of the cabinet or the room, named by its colour in the accepted picture.
    pub fn cabinet_shade(&self, accepted_shade: u32) -> Rgb {
        follow(self.cabinet, Self::default().cabinet, accepted_shade)
    }

    /// A shade on a drum's face, named by its colour in the accepted picture.
    pub fn face_shade(&self, accepted_shade: u32) -> Rgb {
        follow(self.drum_face, Self::default().drum_face, accepted_shade)
    }

    /// A light, named by its colour in the accepted picture.
    pub fn light_shade(&self, accepted_shade: u32) -> Rgb {
        follow(self.light, Self::default().light, accepted_shade)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_accepted_values_give_the_accepted_shades_exactly() {
        let colors = Colors::default();
        for shade in [0x0f1d36, 0x274a85, 0x3d64a6, 0xcfe2ff, 0x5f9dff, 0x010307] {
            assert_eq!(colors.cabinet_shade(shade), rgb(shade));
            assert_eq!(colors.face_shade(shade), rgb(shade));
            assert_eq!(colors.light_shade(shade), rgb(shade));
        }
    }

    #[test]
    fn each_value_moves_its_own_shades_and_no_others() {
        let colors = Colors {
            cabinet: 0x3a3a6b,
            ..Colors::default()
        };
        let top = colors.cabinet_shade(0x274a85);
        assert_eq!(top[0], rgb(0x274a85)[0] * 2.0);
        assert_eq!(top[1..], rgb(0x274a85)[1..]);
        assert_eq!(colors.face_shade(0x21407a), rgb(0x21407a));
        assert_eq!(colors.light_shade(0xd4e7ff), rgb(0xd4e7ff));
    }

    #[test]
    fn a_shade_never_leaves_the_range_of_a_colour() {
        let colors = Colors {
            cabinet: 0xffffff,
            drum_face: 0,
            ..Colors::default()
        };
        assert_eq!(colors.cabinet_shade(0x3d64a6), [1.0; 3]);
        assert_eq!(colors.face_shade(0xcfe2ff), [0.0; 3]);
    }
}
