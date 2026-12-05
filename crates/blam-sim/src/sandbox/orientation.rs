//! Forge world-point quantization, 20-bit cube-map + 14-bit yaw orientation
//! compression, and 3-axis Euler rotation snapping.
//!
//! Mirrors CU4 routines:
//! - World points: `0x512fc0` (axis bit widths), `0x50e340` / `0x50e760`
//!   (encode), `0x50e990` (decode).
//! - Orientation: `0x330da0` (encode), `0x3f57d0` (20-bit unit-vector decode),
//!   `0x2aaea0` (tangent frame from `up`), `0x2ab000` + `0x1a0240` (yaw rotate).
//! - Rotation snapping: `0x85dad0` (`[0, 90, 45, 30, 15, 5]°`), `0x256d30`
//!   (Euler→basis), `0x307400` (3-axis Euler snapper), `0x2ff820` (Global vs
//!   Local relative basis composition).

use serde::{Deserialize, Serialize};

use crate::bitstream::{BitReader, BitWriter};
use crate::{Result, SimError};

/// 20-bit cube-map face stride from `0xc79ce0` (`0x2aaaa`).
pub const UNIT_VEC_20BIT_FACE_STRIDE: i32 = 174_762;
/// 20-bit cube-map grid stride from `0xc79ce4` (`0x1a1`).
pub const UNIT_VEC_20BIT_GRID_STRIDE: i32 = 417;
/// 20-bit cube-map axis quantizer scale (`0x330da0`).
pub const UNIT_VEC_20BIT_SCALE: f32 = 207.99998;
/// 20-bit cube-map max per-axis cell index (`0x19f`).
pub const UNIT_VEC_20BIT_MAX_CELL: i32 = 415;

/// 14-bit yaw quantization scale (`16384 / (2 * PI)` in `0x330da0`).
pub const YAW_14BIT_ENCODE_SCALE: f32 = 2607.5945;
/// Exact 14-bit yaw dequantization step (`0x39c90fdb` in `0x32d810` / `0x407c50`).
pub const YAW_14BIT_DECODE_STEP: f32 = f32::from_bits(0x39c9_0fdb);
/// Exact 14-bit yaw dequantization offset (`0xc0490cb7`, `-PI + step/2`).
pub const YAW_14BIT_DECODE_OFFSET: f32 = f32::from_bits(0xc049_0cb7);

/// 6-entry rotation snap degree table at `0x85dad0`.
pub const ROTATION_SNAP_DEGREES: [i32; 6] = [0, 90, 45, 30, 15, 5];

/// 3D vector (`[f32; 3]`, X forward, Y left, Z up in Halo world coordinates).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[repr(C)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const X: Self = Self {
        x: 1.0,
        y: 0.0,
        z: 0.0,
    };
    pub const Y: Self = Self {
        x: 0.0,
        y: 1.0,
        z: 0.0,
    };
    pub const Z: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 1.0,
    };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub const fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }

    pub const fn from_array(a: [f32; 3]) -> Self {
        Self {
            x: a[0],
            y: a[1],
            z: a[2],
        }
    }

    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }

    pub fn cross(self, rhs: Self) -> Self {
        Self {
            x: self.y * rhs.z - self.z * rhs.y,
            y: self.z * rhs.x - self.x * rhs.z,
            z: self.x * rhs.y - self.y * rhs.x,
        }
    }

    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }

    pub fn normalized(self) -> Self {
        let len = self.length();
        if len >= 0.0001 {
            Self {
                x: self.x / len,
                y: self.y / len,
                z: self.z / len,
            }
        } else {
            self
        }
    }

    pub fn scale(self, s: f32) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            z: self.z * s,
        }
    }
}

impl core::ops::Add for Vec3 {
    type Output = Self;

    fn add(self, rhs: Self) -> Self {
        Self {
            x: self.x + rhs.x,
            y: self.y + rhs.y,
            z: self.z + rhs.z,
        }
    }
}

impl core::ops::Sub for Vec3 {
    type Output = Self;

    fn sub(self, rhs: Self) -> Self {
        Self {
            x: self.x - rhs.x,
            y: self.y - rhs.y,
            z: self.z - rhs.z,
        }
    }
}

/// 3x3 column-vector orthonormal orientation basis (`[forward, left, up]`),
/// matching `PlayerEditorState::hold_transform` (`+0x40..+0x64`) and
/// `snap_reference_basis` (`+0x70..+0x94`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct Basis3 {
    pub forward: Vec3,
    pub left: Vec3,
    pub up: Vec3,
}

impl Default for Basis3 {
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Basis3 {
    pub const IDENTITY: Self = Self {
        forward: Vec3::X,
        left: Vec3::Y,
        up: Vec3::Z,
    };

    pub const ZERO: Self = Self {
        forward: Vec3::ZERO,
        left: Vec3::ZERO,
        up: Vec3::ZERO,
    };

    /// Builds a right-handed basis from `forward` and `up` with `left = up × forward`
    /// (matching `0x407c50` case 11 and `0x307400`).
    pub fn from_forward_up(forward: Vec3, up: Vec3) -> Self {
        let f = forward.normalized();
        let u = up.normalized();
        let l = u.cross(f).normalized();
        Self {
            forward: f,
            left: l,
            up: u,
        }
    }

    pub fn to_cols_flat(self) -> [f32; 9] {
        [
            self.forward.x,
            self.forward.y,
            self.forward.z,
            self.left.x,
            self.left.y,
            self.left.z,
            self.up.x,
            self.up.y,
            self.up.z,
        ]
    }

    pub fn from_cols_flat(m: [f32; 9]) -> Self {
        Self {
            forward: Vec3::new(m[0], m[1], m[2]),
            left: Vec3::new(m[3], m[4], m[5]),
            up: Vec3::new(m[6], m[7], m[8]),
        }
    }

    /// Determinant of the 3x3 matrix (`0x2ff820` checks `det == 0.0` to decide
    /// whether `snap_reference_basis` is initialized).
    pub fn determinant(self) -> f32 {
        self.forward.dot(self.left.cross(self.up))
    }

    /// Column-major 3x3 matrix multiply `self * rhs`, matching `0x2582c0`.
    pub fn mat_mul(self, rhs: Self) -> Self {
        let a = self.to_cols_flat();
        let b = rhs.to_cols_flat();
        let mut out = [0.0f32; 9];
        for col in 0..3 {
            let bx = b[col * 3];
            let by = b[col * 3 + 1];
            let bz = b[col * 3 + 2];
            out[col * 3] = bx * a[0] + by * a[3] + bz * a[6];
            out[col * 3 + 1] = bx * a[1] + by * a[4] + bz * a[7];
            out[col * 3 + 2] = bx * a[2] + by * a[5] + bz * a[8];
        }
        Self::from_cols_flat(out)
    }

    /// General 3x3 matrix inverse, matching `0x258190`. Returns `None` if
    /// singular (`det == 0.0`).
    pub fn inverse(self) -> Option<Self> {
        let det = self.determinant();
        if det == 0.0 {
            return None;
        }
        let inv_det = 1.0 / det;
        let m = self.to_cols_flat();
        let mut out = [0.0f32; 9];
        for i in 0..3 {
            let i_next = (i + 1) % 3;
            let i_prev = (i + 2) % 3;
            for j in 0..3 {
                let j_next = (j + 1) % 3;
                let j_prev = (j + 2) % 3;
                let cofactor = m[i_next * 3 + j_next] * m[i_prev * 3 + j_prev]
                    - m[i_next * 3 + j_prev] * m[i_prev * 3 + j_next];
                out[j * 3 + i] = cofactor * inv_det;
            }
        }
        Some(Self::from_cols_flat(out))
    }

    /// Transforms a local-space vector into parent/world space.
    pub fn transform_vec(self, v: Vec3) -> Vec3 {
        Vec3::new(
            v.x * self.forward.x + v.y * self.left.x + v.z * self.up.x,
            v.x * self.forward.y + v.y * self.left.y + v.z * self.up.y,
            v.x * self.forward.z + v.y * self.left.z + v.z * self.up.z,
        )
    }
}

impl core::ops::Mul for Basis3 {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        self.mat_mul(rhs)
    }
}

/// Axis-aligned world bounds (`[x_min, x_max, y_min, y_max, z_min, z_max]`),
/// stored at `MapVariant + 0x2c8`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[repr(C)]
pub struct WorldBounds {
    pub x_min: f32,
    pub x_max: f32,
    pub y_min: f32,
    pub y_max: f32,
    pub z_min: f32,
    pub z_max: f32,
}

impl Default for WorldBounds {
    fn default() -> Self {
        Self {
            x_min: -500.0,
            x_max: 500.0,
            y_min: -500.0,
            y_max: 500.0,
            z_min: -500.0,
            z_max: 500.0,
        }
    }
}

impl WorldBounds {
    pub fn clamp(&self, p: Vec3) -> Vec3 {
        Vec3::new(
            p.x.clamp(self.x_min, self.x_max),
            p.y.clamp(self.y_min, self.y_max),
            p.z.clamp(self.z_min, self.z_max),
        )
    }

    pub fn contains(&self, p: Vec3) -> bool {
        p.x >= self.x_min
            && p.x <= self.x_max
            && p.y >= self.y_min
            && p.y <= self.y_max
            && p.z >= self.z_min
            && p.z <= self.z_max
    }

    /// Computes per-axis bit widths `[bits_x, bits_y, bits_z]` for a given
    /// quantization precision (`16` for Requests 0/10, `21` for Request 11),
    /// mirroring `0x512fc0`.
    pub fn axis_bit_widths(&self, precision_bits: u32) -> [u32; 3] {
        let (half_step, full_step) = if precision_bits < 17 {
            let scale = (1u32 << ((16 - precision_bits) & 0x1f)) as f32;
            (scale * 0.008_333_334_f32, scale * 0.016_666_668_f32)
        } else {
            let scale = (1u32 << ((precision_bits - 16) & 0x1f)) as f32;
            (0.008_333_334_f32 / scale, 0.016_666_668_f32 / scale)
        };

        if half_step < 0.0001 {
            return [26, 26, 26];
        }

        let calc_axis = |span: f32| -> u32 {
            let steps = (span / full_step).ceil() as i32;
            let capped = steps.min(0x80_0000);
            if capped <= 0 {
                return 0;
            }
            let u = capped as u32;
            let msb = 31 - u.leading_zeros();
            let extra = u32::from((u & ((1u32 << msb) - 1)) != 0);
            (msb + extra).min(26)
        };

        [
            calc_axis(self.x_max - self.x_min),
            calc_axis(self.y_max - self.y_min),
            calc_axis(self.z_max - self.z_min),
        ]
    }
}

/// Encodes a world point using the simulation's bounded world-point format
/// (`0x50e760` + `0x50e340`): 1-bit `in_bounds = 1` followed by `[bx, by, bz]`
/// quantized axis coordinates.
pub fn encode_world_point(
    w: &mut BitWriter,
    point: Vec3,
    precision_bits: u32,
    bounds: &WorldBounds,
) -> Result<()> {
    let bits = bounds.axis_bit_widths(precision_bits);
    let quant = |v: f32, min: f32, max: f32, b: u32| -> u32 {
        if b == 0 {
            return 0;
        }
        let clamped = v.clamp(min, max);
        let levels = 1u32 << (b & 0x1f);
        let q = (((clamped - min) * levels as f32) / (max - min)) as i32;
        q.clamp(0, (levels - 1) as i32) as u32
    };

    w.write_bool(true);
    w.write_u32(quant(point.x, bounds.x_min, bounds.x_max, bits[0]), bits[0])?;
    w.write_u32(quant(point.y, bounds.y_min, bounds.y_max, bits[1]), bits[1])?;
    w.write_u32(quant(point.z, bounds.z_min, bounds.z_max, bits[2]), bits[2])?;
    Ok(())
}

/// Decodes a world point encoded with [`encode_world_point`], mirroring
/// `0x50e990` (including the optional BSP-index skip when `in_bounds == false`).
pub fn decode_world_point(
    r: &mut BitReader<'_>,
    precision_bits: u32,
    bounds: &WorldBounds,
) -> Result<Vec3> {
    let in_bounds = r.read_bool()?;
    if !in_bounds {
        let _bsp_index = r.read_opt_u32(5)?;
    }
    let bits = bounds.axis_bit_widths(precision_bits);
    let dequant = |raw: u32, min: f32, max: f32, b: u32| -> f32 {
        if b == 0 {
            return min;
        }
        let levels = (1u32 << (b & 0x1f)) as f32;
        ((max - min) / levels) * (raw as f32 + 0.5) + min
    };

    let qx = r.read_u32(bits[0])?;
    let qy = r.read_u32(bits[1])?;
    let qz = r.read_u32(bits[2])?;

    Ok(Vec3::new(
        dequant(qx, bounds.x_min, bounds.x_max, bits[0]),
        dequant(qy, bounds.y_min, bounds.y_max, bits[1]),
        dequant(qz, bounds.z_min, bounds.z_max, bits[2]),
    ))
}

/// Computes the deterministic tangent frame `(basis_0, basis_1)` perpendicular
/// to `up`, mirroring `0x2aaea0`.
pub fn tangent_frame_from_up(up: Vec3) -> (Vec3, Vec3) {
    let ax = up.x.abs();
    let ay = up.y.abs();
    let (mut bx, mut by, mut bz) = if ay <= ax {
        (up.z, 0.0, -up.x)
    } else {
        (0.0, up.z, -up.y)
    };
    let len = (bx * bx + by * by + bz * bz).sqrt();
    if len >= 0.0001 {
        bx /= len;
        by /= len;
        bz /= len;
    }
    let b0 = Vec3::new(bx, by, bz);
    let b1 = up.cross(b0).normalized();
    (b0, b1)
}

/// Rotates `vec` around unit `axis` by `(sin_a, cos_a)` using Rodrigues'
/// formula (`v*cos + (axis×v)*sin + axis*(axis·v)*(1-cos)`), mirroring `0x1a0240`.
pub fn rotate_vector_around_axis(vec: Vec3, axis: Vec3, sin_a: f32, cos_a: f32) -> Vec3 {
    let parallel = axis.scale(vec.dot(axis) * (1.0 - cos_a));
    let perp = vec.scale(cos_a);
    let cross = axis.cross(vec).scale(sin_a);
    parallel + perp + cross
}

/// Reconstructs `forward` from `up` and quantized `yaw` (radians), mirroring `0x2ab000`.
pub fn forward_from_up_and_yaw(up: Vec3, yaw_rad: f32) -> Vec3 {
    let (b0, _) = tangent_frame_from_up(up);
    let (sin_a, cos_a) = if yaw_rad == core::f32::consts::PI || yaw_rad == -core::f32::consts::PI {
        (0.0_f32, -1.0_f32)
    } else {
        yaw_rad.sin_cos()
    };
    rotate_vector_around_axis(b0, up, sin_a, cos_a).normalized()
}

/// Quantizes a unit vector onto the 20-bit cube-map grid, mirroring `0x330da0`.
pub fn quantize_unit_vector_20bit(v: Vec3) -> u32 {
    let ax = v.x.abs();
    let ay = v.y.abs();
    let az = v.z.abs();

    let (face, u, w) = if ax <= ay {
        if ay <= az {
            let face = if v.z > 0.0 { 2 } else { 5 };
            (face, v.x / az, v.y / az)
        } else {
            let face = if v.y > 0.0 { 1 } else { 4 };
            (face, v.x / ay, v.z / ay)
        }
    } else if ax <= az {
        let face = if v.z > 0.0 { 2 } else { 5 };
        (face, v.x / az, v.y / az)
    } else {
        let face = if v.x > 0.0 { 0 } else { 3 };
        (face, v.y / ax, v.z / ax)
    };

    let iu = ((u * UNIT_VEC_20BIT_SCALE + UNIT_VEC_20BIT_SCALE) as i32)
        .clamp(0, UNIT_VEC_20BIT_MAX_CELL);
    let iw = ((w * UNIT_VEC_20BIT_SCALE + UNIT_VEC_20BIT_SCALE) as i32)
        .clamp(0, UNIT_VEC_20BIT_MAX_CELL);

    (iu * UNIT_VEC_20BIT_GRID_STRIDE + iw + face * UNIT_VEC_20BIT_FACE_STRIDE) as u32
}

/// Dequantizes a 20-bit cube-map index back to a unit vector, mirroring `0x3f57d0`.
pub fn dequantize_unit_vector_20bit(raw: u32) -> Vec3 {
    let raw = raw as i32;
    let face = raw / UNIT_VEC_20BIT_FACE_STRIDE;
    let rem = raw - face * UNIT_VEC_20BIT_FACE_STRIDE;
    let iu = rem / UNIT_VEC_20BIT_GRID_STRIDE;
    let iw = rem - iu * UNIT_VEC_20BIT_GRID_STRIDE;

    let grid = UNIT_VEC_20BIT_GRID_STRIDE;
    let half = 1.0_f32 / (grid - 1) as f32;
    let step = 2.0_f32 / (grid - 1) as f32;

    let fu = if iu * 2 == grid - 2 {
        0.0
    } else {
        (iu as f32 * step + half) - 1.0
    };
    let fw = if iw * 2 == grid - 2 {
        0.0
    } else {
        (iw as f32 * step + half) - 1.0
    };

    let v = match face {
        0 => Vec3::new(1.0, fu, fw),
        1 => Vec3::new(fu, 1.0, fw),
        2 => Vec3::new(fu, fw, 1.0),
        3 => Vec3::new(-1.0, fu, fw),
        4 => Vec3::new(fu, -1.0, fw),
        5 => Vec3::new(fu, fw, -1.0),
        _ => Vec3::Z,
    };
    v.normalized()
}

/// Encodes `(forward, up)` using Halo's 15-bit (vertical) or 35-bit (tilted)
/// orientation bitstream format, mirroring `0x330da0`.
pub fn encode_orientation(w: &mut BitWriter, forward: Vec3, up: Vec3) -> Result<()> {
    let reconstructed_up = if up.x.abs() < 0.0001
        && up.y.abs() < 0.0001
        && (up.z - 1.0).abs() < 0.0001
    {
        w.write_bool(true);
        Vec3::Z
    } else {
        w.write_bool(false);
        let idx = quantize_unit_vector_20bit(up);
        w.write_u32(idx, 20)?;
        dequantize_unit_vector_20bit(idx)
    };

    let (b0, b1) = tangent_frame_from_up(reconstructed_up);
    let yaw = forward.dot(b1).atan2(forward.dot(b0));
    let qyaw = (((yaw + core::f32::consts::PI) * YAW_14BIT_ENCODE_SCALE) as i32).clamp(0, 0x3fff);
    w.write_u32(qyaw as u32, 14)?;
    Ok(())
}

/// Decodes `(forward, up)` from the simulation's orientation bitstream format,
/// mirroring `0x407c50` (case 11) and `0x32d810`.
pub fn decode_orientation(r: &mut BitReader<'_>) -> Result<(Vec3, Vec3)> {
    let up = if r.read_bool()? {
        Vec3::Z
    } else {
        let idx = r.read_u32(20)?;
        dequantize_unit_vector_20bit(idx)
    };
    let qyaw = r.read_u32(14)?;
    let yaw = qyaw as f32 * YAW_14BIT_DECODE_STEP + YAW_14BIT_DECODE_OFFSET;
    let forward = forward_from_up_and_yaw(up, yaw);
    Ok((forward, up))
}

/// Rotation snap setting (`Request 12`, `editor + 0xc8`, table `0x85dad0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum RotationSnap {
    #[default]
    Off = 0,
    Deg90 = 1,
    Deg45 = 2,
    Deg30 = 3,
    Deg15 = 4,
    Deg5 = 5,
}

impl RotationSnap {
    pub fn from_index(idx: u8) -> Result<Self> {
        match idx {
            0 => Ok(Self::Off),
            1 => Ok(Self::Deg90),
            2 => Ok(Self::Deg45),
            3 => Ok(Self::Deg30),
            4 => Ok(Self::Deg15),
            5 => Ok(Self::Deg5),
            other => Err(SimError::InvalidSnapIndex(other)),
        }
    }

    pub const fn degrees(self) -> i32 {
        ROTATION_SNAP_DEGREES[self as usize]
    }

    pub fn radians(self) -> f32 {
        self.degrees() as f32 * 0.017_453_292_f32
    }
}

/// Rotation axes mode (`Request 14`, `editor + 0x38`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[repr(u8)]
pub enum RotationAxesMode {
    #[default]
    Global = 0,
    Local = 1,
}

impl RotationAxesMode {
    pub const fn from_bool(local: bool) -> Self {
        if local {
            Self::Local
        } else {
            Self::Global
        }
    }

    pub const fn is_local(self) -> bool {
        matches!(self, Self::Local)
    }
}

/// Constructs an orthonormal `Basis3` from `(yaw, pitch, roll)` in radians,
/// mirroring `0x256d30` + `0x307400`'s `left = up × forward` completion.
pub fn basis_from_euler(yaw: f32, pitch: f32, roll: f32) -> Basis3 {
    let (sy, cy) = yaw.sin_cos();
    let (sp, cp) = pitch.sin_cos();
    let (sr, cr) = roll.sin_cos();

    let forward = Vec3::new(
        cy * cp,
        cr * sy - cy * sp * sr,
        sr * sy + cy * sp * cr,
    );
    let up = Vec3::new(-sp, -(cp * sr), cp * cr);
    let left = up.cross(forward);
    Basis3 { forward, left, up }
}

/// Extracts `(yaw, pitch, roll)` in radians from a `Basis3`, matching the
/// extraction inside `0x307400`.
pub fn euler_from_basis(basis: Basis3) -> (f32, f32, f32) {
    let asin_up_x = basis.up.x.clamp(-1.0, 1.0).asin();
    let pitch = -asin_up_x;
    let cos_pitch = pitch.cos();

    let (yaw, roll) = if cos_pitch <= 0.0001 {
        let num = basis.forward.y;
        let den = basis.up.z * basis.forward.x - basis.up.x * basis.forward.z;
        (num.atan2(den), 0.0)
    } else {
        let roll = (-basis.up.y / cos_pitch).atan2(basis.up.z / cos_pitch);
        let num = (basis.up.z * basis.forward.y - basis.up.y * basis.forward.z) / cos_pitch;
        let den = basis.forward.x / cos_pitch;
        (num.atan2(den), roll)
    };

    (yaw, pitch, roll)
}

/// Rounds each of the 3 Euler angles of `basis` to the nearest multiple of
/// `step_rad` and rebuilds the basis, mirroring `0x307400`.
pub fn snap_basis_euler(basis: Basis3, step_rad: f32) -> Basis3 {
    if step_rad <= 0.0 {
        return basis;
    }
    let (yaw, pitch, roll) = euler_from_basis(basis);
    let round_step = |angle: f32| -> f32 {
        let q = angle / step_rad;
        let bias = if q >= 0.0 { 0.5 } else { -0.5 };
        ((q + bias) as i32) as f32 * step_rad
    };
    basis_from_euler(round_step(yaw), round_step(pitch), round_step(roll))
}

/// Applies Forge's per-tick held-object rotation snapper (`0x2ff820`):
/// - When `snap == Off`: returns `current` unchanged.
/// - When `reference` is singular (e.g. zeroed on grab or Request 12): snaps
///   `current` directly in world axes.
/// - `Global`: `snap(current * inv(ref)) * ref`
/// - `Local`:  `ref * snap(inv(ref) * current)`
pub fn snap_held_basis(
    current: Basis3,
    reference: Basis3,
    snap: RotationSnap,
    axes_mode: RotationAxesMode,
) -> Basis3 {
    if snap == RotationSnap::Off {
        return current;
    }
    let step = snap.radians();
    let Some(inv_ref) = reference.inverse() else {
        return snap_basis_euler(current, step);
    };
    match axes_mode {
        RotationAxesMode::Global => {
            let delta = current * inv_ref;
            let snapped = snap_basis_euler(delta, step);
            snapped * reference
        }
        RotationAxesMode::Local => {
            let delta = inv_ref * current;
            let snapped = snap_basis_euler(delta, step);
            reference * snapped
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_vec_close(a: Vec3, b: Vec3, eps: f32) {
        let d = (a - b).length();
        assert!(d <= eps, "expected {a:?} ~= {b:?} (dist={d}, eps={eps})");
    }

    #[test]
    fn world_point_round_trip_16bit_and_21bit() {
        let bounds = WorldBounds {
            x_min: -120.0,
            x_max: 140.0,
            y_min: -80.0,
            y_max: 220.0,
            z_min: -30.0,
            z_max: 90.0,
        };
        let point = Vec3::new(37.125, -14.75, 19.5);

        for (bits, tol) in [(16, 0.02), (21, 0.001)] {
            let mut w = BitWriter::new();
            encode_world_point(&mut w, point, bits, &bounds).unwrap();
            let buf = w.finish();
            let decoded = decode_world_point(&mut BitReader::new(&buf), bits, &bounds).unwrap();
            assert_vec_close(decoded, point, tol);
        }
    }

    #[test]
    fn orientation_round_trip_vertical_and_all_six_cube_faces() {
        // Straight-up shortcut takes exactly 1 + 14 = 15 bits
        let mut w = BitWriter::new();
        let fwd = Vec3::new(0.6, 0.8, 0.0).normalized();
        encode_orientation(&mut w, fwd, Vec3::Z).unwrap();
        assert_eq!(w.bit_len(), 15);
        let (df, du) = decode_orientation(&mut BitReader::new(&w.finish())).unwrap();
        assert_vec_close(du, Vec3::Z, 1e-6);
        assert_vec_close(df, fwd, 0.001);

        // Tilted orientations across all 6 dominant cube faces take 1 + 20 + 14 = 35 bits
        let ups = [
            Vec3::new(1.0, 0.25, -0.3).normalized(),  // +X face 0
            Vec3::new(-0.2, 1.0, 0.4).normalized(),   // +Y face 1
            Vec3::new(0.3, -0.25, 1.0).normalized(),  // +Z face 2
            Vec3::new(-1.0, -0.3, 0.2).normalized(),  // -X face 3
            Vec3::new(0.15, -1.0, -0.35).normalized(),// -Y face 4
            Vec3::new(-0.2, 0.3, -1.0).normalized(),  // -Z face 5
        ];

        for up in ups {
            let (b0, b1) = tangent_frame_from_up(up);
            let fwd = (b0.scale(0.5_f32.cos()) + b1.scale(0.5_f32.sin())).normalized();

            let mut w = BitWriter::new();
            encode_orientation(&mut w, fwd, up).unwrap();
            assert_eq!(w.bit_len(), 35);
            let (df, du) = decode_orientation(&mut BitReader::new(&w.finish())).unwrap();
            assert_vec_close(du, up, 0.006);
            assert_vec_close(df, fwd, 0.008);
            assert!(df.dot(du).abs() < 0.005);
        }
    }

    #[test]
    fn euler_round_trip_and_3axis_snapping() {
        let b = basis_from_euler(0.4, -0.3, 0.7);
        assert!(b.forward.dot(b.up).abs() < 1e-6);
        assert!(b.forward.dot(b.left).abs() < 1e-6);
        assert!((b.determinant() - 1.0).abs() < 1e-5);

        let (y, p, r) = euler_from_basis(b);
        assert!((y - 0.4).abs() < 1e-5);
        assert!((p - (-0.3)).abs() < 1e-5);
        assert!((r - 0.7).abs() < 1e-5);

        // Snap a 41-degree yaw, -28-degree pitch, 17-degree roll to 15-degree grid
        // -> (45°, -30°, 15°)
        let deg = core::f32::consts::PI / 180.0;
        let tilted = basis_from_euler(41.0 * deg, -28.0 * deg, 17.0 * deg);
        let snapped = snap_basis_euler(tilted, RotationSnap::Deg15.radians());
        let (sy, sp, sr) = euler_from_basis(snapped);
        assert!((sy / deg - 45.0).abs() < 1e-3);
        assert!((sp / deg - (-30.0)).abs() < 1e-3);
        assert!((sr / deg - 15.0).abs() < 1e-3);

        // Zero reference falls back to world-axis snap; Global & Local preserve orthogonality
        let ref_basis = basis_from_euler(30.0 * deg, 0.0, 0.0);
        let cur = basis_from_euler(73.0 * deg, 0.0, 0.0);
        let snapped_g = snap_held_basis(cur, ref_basis, RotationSnap::Deg45, RotationAxesMode::Global);
        let (gy, _, _) = euler_from_basis(snapped_g);
        // 73° relative to 30° = 43°, snaps to 45° -> 30° + 45° = 75°
        assert!((gy / deg - 75.0).abs() < 1e-3);

        let snapped_l = snap_held_basis(cur, ref_basis, RotationSnap::Deg45, RotationAxesMode::Local);
        let (ly, _, _) = euler_from_basis(snapped_l);
        assert!((ly / deg - 75.0).abs() < 1e-3);
    }

    #[test]
    fn snap_index_rejects_out_of_bounds() {
        for i in 0..=5 {
            assert!(RotationSnap::from_index(i).is_ok());
        }
        assert_eq!(RotationSnap::from_index(6), Err(SimError::InvalidSnapIndex(6)));
        assert_eq!(RotationSnap::from_index(7), Err(SimError::InvalidSnapIndex(7)));
    }
}
