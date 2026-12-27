//! Shape and aim shared by the regular stager and the remaster light list.
//! Only scenario placements have a target. Object attachments use their markers.
use super::{stage::rotate_euler, Struct};

pub struct ScenarioLight {
    pub kind: u16,
    pub fov_rad: f32,
    pub falloff: f32,
    pub cutoff: f32,
    /// Unit vector in map space. A round light has no projection axis.
    pub aim: Option<[f32; 3]>,
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

impl ScenarioLight {
    /// Read the MCC scenario's 0x6c placement and its palette light. A custom
    /// shape replaces the entire frustum, including the full angle in radians.
    pub fn read(placement: Struct<'_>, light: Struct<'_>) -> Self {
        let (kind, shape) = if placement.u16(0x3e) & 1 != 0 {
            (placement.u16(0x3c), placement.at(0x58))
        } else {
            (light.u16(4), light.at(0x20))
        };
        let aim = matches!(kind, 2 | 3).then(|| {
            let axis = rotate_euler(placement.vec3(0x14), [0., 0., 1.]);
            let from = placement.vec3(8);
            let to = placement.vec3(0x4c);
            let delta = std::array::from_fn(|i| to[i] - from[i]);
            let length = dot(delta, delta).sqrt();
            // Projectors use local +Z for missing targets or a skew of over 60°.
            if length.is_finite() && length > 1e-6 && dot(delta, axis) >= 0.5 * length {
                delta.map(|v| v / length)
            } else {
                axis
            }
        });
        Self {
            kind,
            fov_rad: shape.f32(8),
            falloff: shape.f32(12),
            cutoff: shape.f32(16),
            aim,
        }
    }

    /// IR and the placement fallback both apply the object rotation. Project
    /// the world direction onto its basis so the rotation is applied just once.
    pub fn local_direction(&self, rotation: [f32; 3]) -> [f32; 3] {
        let Some(aim) = self.aim else {
            return [1., 0., 0.];
        };
        [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
            .map(|basis| dot(aim, rotate_euler(rotation, basis)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::h2::testmap::TestMap;
    use std::f32::consts::FRAC_PI_2;

    fn fixture(custom: bool, kind: u16, target: [f32; 3]) -> ScenarioLight {
        let mut map = TestMap::new();
        let (_, scnr) = map.tag(b"scnr", "scene", 0x100);
        let at = map.block(scnr + 0xe8, 1, 0x6c);
        let (_, def) = map.tag(b"ligh", "projector", 0x80);
        map.u32s(at + 8, &[1., 2., 3.].map(f32::to_bits));
        map.u32s(at + 0x14, &[0.6, 0., -FRAC_PI_2].map(f32::to_bits));
        map.u32s(at + 0x3c, &[u32::from(kind) | (u32::from(custom) << 16)]);
        map.u32s(at + 0x4c, &target.map(f32::to_bits));
        map.u32s(at + 0x60, &[1.2, 3., 7.].map(f32::to_bits));
        map.u32s(def + 4, &[2]);
        map.u32s(def + 0x28, &[0.4, 1., 4.].map(f32::to_bits));
        let cache = map.open();
        let placement = cache
            .scenario()
            .unwrap()
            .root
            .block(0xe8, 0x6c)
            .get(0)
            .unwrap();
        ScenarioLight::read(
            placement,
            Struct {
                file: &cache.map,
                at: def,
            },
        )
    }

    #[test]
    fn the_placement_flag_controls_shape_and_range() {
        let from_tag = fixture(false, 0, [1., 3., 3.]);
        assert_eq!(
            (
                from_tag.kind,
                from_tag.fov_rad,
                from_tag.falloff,
                from_tag.cutoff
            ),
            (2, 0.4, 1., 4.)
        );
        let from_map = fixture(true, 3, [1., 3., 3.]);
        assert_eq!(
            (
                from_map.kind,
                from_map.fov_rad,
                from_map.falloff,
                from_map.cutoff
            ),
            (3, 1.2, 3., 7.)
        );
        assert!(fixture(true, 0, [1., 3., 3.]).aim.is_none());
    }

    #[test]
    fn skewed_aim_survives_the_placement_rotation_once() {
        let light = fixture(true, 2, [4., 6., 3.]);
        let rot = [0.6, 0., -FRAC_PI_2];
        let emitted = rotate_euler(rot, light.local_direction(rot));
        for actual in [light.aim.unwrap(), emitted] {
            for (got, expected) in actual.into_iter().zip([0.6, 0.8, 0.]) {
                assert!((got - expected).abs() < 1e-5);
            }
        }
    }

    #[test]
    fn invalid_targets_use_the_rotated_axis() {
        for target in [
            [1., 2., 3.],
            [1., -1., 3.],
            [f32::NAN, 1., 0.],
            [8., 3., 3.],
        ] {
            let dir = fixture(true, 2, target).aim.unwrap();
            assert!((dir[1] - 1.).abs() < 1e-6);
        }
    }
}
